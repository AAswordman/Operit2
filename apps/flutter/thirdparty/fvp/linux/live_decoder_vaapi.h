#pragma once
#include "../lib/src/live_decoder.h"
#include <mdk/Player.h>
extern "C" {
#include <libavcodec/avcodec.h>
#include <libavutil/hwcontext.h>
#include <libavutil/hwcontext_vaapi.h>
}
#include <functional>
#include <cstring>

namespace fvp::live {
/// Decodes complete H.264 packets with VAAPI and imports native surfaces into the renderer.
class VaapiDecoder final : public Decoder {
public:
    /// Stores the texture owner's native GPU presentation callback.
    VaapiDecoder(int64_t handle, std::function<void(const mdk::VideoFrame&)> output)
        : handle_(handle), output_(std::move(output)) {}
    /// Releases decoder state after all imported GPU surface references have been retained.
    ~VaapiDecoder() override {
        avcodec_free_context(&codec_);
        av_buffer_unref(&device_);
        mdkVideoBufferPoolFree(&pool_);
    }
    /// Requires a VAAPI device and an H.264 decoder that supports that device type.
    bool open() override {
        const auto implementation = avcodec_find_decoder(AV_CODEC_ID_H264);
        if (!implementation) return false;
        bool hardware = false;
        for (int index = 0; const auto config = avcodec_get_hw_config(implementation, index); ++index) {
            if (config->device_type == AV_HWDEVICE_TYPE_VAAPI &&
                (config->methods & AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX)) hardware = true;
        }
        if (!hardware || av_hwdevice_ctx_create(&device_, AV_HWDEVICE_TYPE_VAAPI, nullptr, nullptr, 0) < 0) return false;
        codec_ = avcodec_alloc_context3(implementation);
        if (!codec_) return false;
        codec_->hw_device_ctx = av_buffer_ref(device_);
        codec_->get_format = format;
        codec_->flags |= AV_CODEC_FLAG_LOW_DELAY;
        codec_->thread_count = 1;
        codec_->thread_type = 0;
        codec_->pkt_timebase = {1, 1000000};
        return codec_->hw_device_ctx && avcodec_open2(codec_, implementation, nullptr) >= 0;
    }
    /// Submits a complete access unit without an AVFormatContext or parser.
    bool decode(const uint8_t* data, size_t size, int64_t pts, bool key) override {
        auto packet = av_packet_alloc();
        if (!packet) return false;
        if (av_new_packet(packet, int(size)) < 0) { av_packet_free(&packet); return false; }
        memcpy(packet->data, data, size);
        packet->pts = packet->dts = pts;
        if (key) packet->flags |= AV_PKT_FLAG_KEY;
        auto result = avcodec_send_packet(codec_, packet);
        if (result == AVERROR(EAGAIN) && poll()) result = avcodec_send_packet(codec_, packet);
        av_packet_free(&packet);
        return result >= 0 && poll();
    }
    /// Clears prediction references before a replacement IDR.
    bool reset() override { avcodec_flush_buffers(codec_); return true; }
    /// Imports GPU output while retaining the FFmpeg frame until MDK releases it.
    bool poll() override {
        for (;;) {
            auto frame = av_frame_alloc();
            if (!frame) return false;
            const auto result = avcodec_receive_frame(codec_, frame);
            if (result == AVERROR(EAGAIN)) { av_frame_free(&frame); return true; }
            if (result < 0 || frame->format != AV_PIX_FMT_VAAPI || !frame->hw_frames_ctx) {
                av_frame_free(&frame); return false;
            }
            const auto frames = reinterpret_cast<AVHWFramesContext*>(frame->hw_frames_ctx->data);
            const auto device = reinterpret_cast<AVVAAPIDeviceContext*>(frames->device_ctx->hwctx);
            mdk::VAAPIResource resource{};
            resource.surface = VASurfaceID(uintptr_t(frame->data[3]));
            resource.display = device->display;
            resource.opaque = frame;
            resource.unref = release;
            const auto pts = frame->pts;
            auto output = mdk::VideoFrame::from(&pool_, resource, frame->width, frame->height);
            if (!output) return false;
            output.setTimestamp(double(pts) / 1000000);
            output_(output);
            presented(handle_, pts);
        }
    }
    /// Identifies the required hardware decode path.
    const char* name() const override { return "FFmpeg VAAPI GPU surface (direct AU)"; }
private:
    /// Rejects software pixel formats during FFmpeg hardware negotiation.
    static AVPixelFormat format(AVCodecContext*, const AVPixelFormat* formats) {
        for (; *formats != AV_PIX_FMT_NONE; ++formats)
            if (*formats == AV_PIX_FMT_VAAPI) return *formats;
        return AV_PIX_FMT_NONE;
    }
    /// Returns a VAAPI surface to its FFmpeg pool after rendering releases it.
    static void release(const void* value) {
        auto frame = const_cast<AVFrame*>(static_cast<const AVFrame*>(value));
        av_frame_free(&frame);
    }
    int64_t handle_;
    std::function<void(const mdk::VideoFrame&)> output_;
    AVCodecContext* codec_ = nullptr;
    AVBufferRef* device_ = nullptr;
    mdkVideoBufferPool* pool_ = nullptr;
};
}
