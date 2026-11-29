#pragma once
#include "live_decoder.h"
#include "../../lib/src/live_annex_b.h"
#import <VideoToolbox/VideoToolbox.h>
#include <atomic>
#include <mutex>
#include <vector>

/// Presents hardware-decoded IOSurface pixel buffers directly to Flutter.
@interface FvpLiveTexture : NSObject<FlutterTexture>
/// Replaces the pending display frame while retaining native pixel ownership.
- (void)present:(CVPixelBufferRef)frame;
@end
@implementation FvpLiveTexture {
    std::mutex mutex_;
    CVPixelBufferRef frame_;
}
/// Returns a retained decoder buffer without a CPU image copy or Metal blit.
- (CVPixelBufferRef)copyPixelBuffer {
    std::lock_guard lock(mutex_);
    return frame_ ? CVPixelBufferRetain(frame_) : nullptr;
}
/// Keeps only the newest decoded picture for the next Flutter raster pass.
- (void)present:(CVPixelBufferRef)frame {
    std::lock_guard lock(mutex_);
    if (frame_) CVPixelBufferRelease(frame_);
    frame_ = CVPixelBufferRetain(frame);
}
/// Releases the last pixel buffer after texture unregistration.
- (void)dealloc { if (frame_) CVPixelBufferRelease(frame_); }
@end

namespace fvp::live {
/// Uses VideoToolbox hardware decoding without a media reader or playback clock.
class VtDecoder final : public Decoder {
public:
    /// Retains the Flutter texture and registry for asynchronous hardware output.
    VtDecoder(int64_t handle, FvpLiveTexture* texture, NSObject<FlutterTextureRegistry>* registry, int64_t id)
        : handle_(handle), texture_(texture), registry_(registry), textureId_(id) {}
    /// Drains hardware callbacks before releasing their destination texture.
    ~VtDecoder() override {
        releaseSession();
        if (format_) CFRelease(format_);
    }
    /// Defers session creation until the first AU supplies SPS and PPS.
    bool open() override {
        if (@available(macOS 10.13, iOS 17.0, *)) return true;
        return false;
    }
    /// Converts Annex-B lengths once and submits the complete frame directly to VideoToolbox.
    bool decode(const uint8_t* data, size_t size, int64_t pts, bool key) override {
        const auto nals = annexB(data, size);
        if (nals.empty() || failed_) return false;
        auto sps = sps_, pps = pps_;
        for (const auto& nal : nals) {
            if ((nal.data[0] & 31) == 7) sps.assign(nal.data, nal.data + nal.size);
            if ((nal.data[0] & 31) == 8) pps.assign(nal.data, nal.data + nal.size);
        }
        if (sps.empty() || pps.empty()) return false;
        if (!session_ || sps != sps_ || pps != pps_) {
            releaseSession();
            if (format_) { CFRelease(format_); format_ = nullptr; }
            sps_ = std::move(sps); pps_ = std::move(pps);
            const uint8_t* sets[] = {sps_.data(), pps_.data()};
            const size_t lengths[] = {sps_.size(), pps_.size()};
            if (CMVideoFormatDescriptionCreateFromH264ParameterSets(nullptr, 2, sets, lengths, 4, &format_) != noErr)
                return false;
            NSDictionary* hardware = nil;
            if (@available(macOS 10.13, iOS 17.0, *)) {
                hardware = @{(__bridge NSString*)kVTVideoDecoderSpecification_RequireHardwareAcceleratedVideoDecoder: @YES};
            } else {
                return false;
            }
            auto attributes = @{
                (__bridge NSString*)kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange),
                (__bridge NSString*)kCVPixelBufferMetalCompatibilityKey: @YES,
                (__bridge NSString*)kCVPixelBufferIOSurfacePropertiesKey: @{},
            };
            VTDecompressionOutputCallbackRecord callback{output, this};
            if (VTDecompressionSessionCreate(nullptr, format_, (__bridge CFDictionaryRef)hardware,
                    (__bridge CFDictionaryRef)attributes, &callback, &session_) != noErr) return false;
            if (VTSessionSetProperty(session_, kVTDecompressionPropertyKey_RealTime, kCFBooleanTrue) != noErr) return false;
        }
        size_t length = 0;
        for (const auto& nal : nals) length += 4 + nal.size;
        CMBlockBufferRef block = nullptr;
        if (CMBlockBufferCreateWithMemoryBlock(nullptr, nullptr, length, nullptr, nullptr, 0, length, 0, &block) != noErr)
            return false;
        size_t offset = 0;
        bool ok = true;
        for (const auto& nal : nals) {
            const uint32_t count = uint32_t(nal.size);
            const uint8_t prefix[] = {uint8_t(count >> 24), uint8_t(count >> 16), uint8_t(count >> 8), uint8_t(count)};
            ok = ok && CMBlockBufferReplaceDataBytes(prefix, block, offset, 4) == noErr &&
                CMBlockBufferReplaceDataBytes(nal.data, block, offset + 4, nal.size) == noErr;
            offset += 4 + nal.size;
        }
        CMSampleTimingInfo timing{kCMTimeInvalid, CMTimeMake(pts, 1000000), kCMTimeInvalid};
        CMSampleBufferRef sample = nullptr;
        ok = ok && CMSampleBufferCreateReady(nullptr, block, format_, 1, 1, &timing, 1, &length, &sample) == noErr;
        if (ok) ok = VTDecompressionSessionDecodeFrame(session_, sample,
            kVTDecodeFrame_EnableAsynchronousDecompression | kVTDecodeFrame_1xRealTimePlayback, nullptr, nullptr) == noErr;
        if (sample) CFRelease(sample);
        CFRelease(block);
        return ok;
    }
    /// Invalidates pending output and recreates references from the next key frame.
    bool reset() override { releaseSession(); return !failed_; }
    /// Propagates asynchronous hardware failures to the receiver controller.
    bool poll() override { return !failed_; }
    /// Identifies the required hardware decode path.
    const char* name() const override { return "VideoToolbox hardware IOSurface (direct AU)"; }
private:
    /// Keeps callbacks alive until VideoToolbox has finished all submitted frames.
    void releaseSession() {
        if (!session_) return;
        discardOutput_ = true;
        VTDecompressionSessionWaitForAsynchronousFrames(session_);
        VTDecompressionSessionInvalidate(session_);
        CFRelease(session_);
        session_ = nullptr;
        discardOutput_ = false;
    }
    /// Publishes the newest native pixel buffer and source timestamp.
    static void output(void* context, void*, OSStatus status, VTDecodeInfoFlags,
                       CVImageBufferRef image, CMTime pts, CMTime) {
        auto self = static_cast<VtDecoder*>(context);
        if (self->discardOutput_) return;
        if (status != noErr) { self->failed_ = true; return; }
        if (!image) return;
        [self->texture_ present:image];
        [self->registry_ textureFrameAvailable:self->textureId_];
        presented(self->handle_, CMTimeConvertScale(pts, 1000000, kCMTimeRoundingMethod_Default).value);
    }
    int64_t handle_;
    FvpLiveTexture* texture_;
    NSObject<FlutterTextureRegistry>* registry_;
    int64_t textureId_;
    VTDecompressionSessionRef session_ = nullptr;
    CMVideoFormatDescriptionRef format_ = nullptr;
    std::vector<uint8_t> sps_, pps_;
    std::atomic<bool> failed_{false};
    std::atomic<bool> discardOutput_{false};
};
}
