#pragma once
#include "../lib/src/live_decoder.h"
#include <media/NdkMediaCodec.h>
#include <android/native_window.h>
#include <cstring>
#include <string>

namespace fvp::live {
/// Sends complete compressed frames directly to a hardware MediaCodec Surface.
class CodecDecoder final : public Decoder {
public:
    /// Retains the Java-selected hardware codec and its native output window.
    CodecDecoder(int64_t handle, std::string name, ANativeWindow* window, int width, int height)
        : handle_(handle), component_(std::move(name)), window_(window), width_(width), height_(height) {}
    /// Stops MediaCodec before releasing its retained Surface reference.
    ~CodecDecoder() override {
        if (codec_) {
            if (started_) AMediaCodec_stop(codec_);
            AMediaCodec_delete(codec_);
        }
        ANativeWindow_release(window_);
    }
    /// Configures direct Surface output and disables frame rate limiting.
    bool open() override {
        codec_ = AMediaCodec_createCodecByName(component_.c_str());
        if (!codec_) return false;
        auto format = AMediaFormat_new();
        AMediaFormat_setString(format, AMEDIAFORMAT_KEY_MIME, "video/avc");
        AMediaFormat_setInt32(format, AMEDIAFORMAT_KEY_WIDTH, width_);
        AMediaFormat_setInt32(format, AMEDIAFORMAT_KEY_HEIGHT, height_);
        AMediaFormat_setInt32(format, "low-latency", 1);
        AMediaFormat_setInt32(format, "priority", 0);
        AMediaFormat_setFloat(format, "operating-rate", 32767.0f);
        const auto result = AMediaCodec_configure(codec_, format, window_, nullptr, 0);
        AMediaFormat_delete(format);
        if (result != AMEDIA_OK) return false;
        started_ = AMediaCodec_start(codec_) == AMEDIA_OK;
        return started_;
    }
    /// Copies only compressed bytes into the codec's input buffer on the worker.
    bool decode(const uint8_t* data, size_t size, int64_t pts, bool key) override {
        // Output must keep draining while waiting for a free hardware input slot.
        for (int attempts = 0; attempts < 100; ++attempts) {
            if (!poll()) return false;
            const auto index = AMediaCodec_dequeueInputBuffer(codec_, 1000);
            if (index == AMEDIACODEC_INFO_TRY_AGAIN_LATER) continue;
            if (index < 0) return false;
            size_t capacity = 0;
            auto input = AMediaCodec_getInputBuffer(codec_, index, &capacity);
            if (!input || capacity < size) return false;
            memcpy(input, data, size);
            return AMediaCodec_queueInputBuffer(codec_, index, 0, size, pts, 0) == AMEDIA_OK;
        }
        return false;
    }
    /// Flushes codec references while retaining the same native presentation Surface.
    bool reset() override { return AMediaCodec_flush(codec_) == AMEDIA_OK; }
    /// Preserves compressed references while submitting only the newest decoded Surface output.
    bool poll() override {
        ssize_t latest = -1;
        int64_t latestPts = 0;
        // Bound each drain so a continuously producing codec cannot starve input or shutdown.
        for (unsigned drained = 0; drained < 16; ++drained) {
            AMediaCodecBufferInfo info{};
            const auto index = AMediaCodec_dequeueOutputBuffer(codec_, &info, 0);
            if (index == AMEDIACODEC_INFO_TRY_AGAIN_LATER) break;
            if (index == AMEDIACODEC_INFO_OUTPUT_FORMAT_CHANGED ||
                index == AMEDIACODEC_INFO_OUTPUT_BUFFERS_CHANGED) continue;
            if (index < 0) {
                if (latest >= 0) AMediaCodec_releaseOutputBuffer(codec_, latest, false);
                return false;
            }
            if (latest >= 0) {
                if (AMediaCodec_releaseOutputBuffer(codec_, latest, false) != AMEDIA_OK) {
                    AMediaCodec_releaseOutputBuffer(codec_, index, false);
                    return false;
                }
                presented(handle_, latestPts, false);
            }
            latest = index;
            latestPts = info.presentationTimeUs;
        }
        if (latest < 0) return true;
        if (AMediaCodec_releaseOutputBuffer(codec_, latest, true) != AMEDIA_OK) return false;
        presented(handle_, latestPts);
        return true;
    }
    /// Identifies the direct hardware Surface path.
    const char* name() const override { return "MediaCodec hardware Surface (direct AU)"; }
private:
    int64_t handle_;
    std::string component_;
    ANativeWindow* window_;
    int width_, height_;
    AMediaCodec* codec_ = nullptr;
    bool started_ = false;
};
}
