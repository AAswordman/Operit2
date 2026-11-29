#pragma once
#include "../../../../lib/src/live_decoder.h"
#include <multimedia/player_framework/native_avcodec_videodecoder.h>
#include <multimedia/player_framework/native_avcapability.h>
#include <multimedia/player_framework/native_avbuffer.h>
#include <multimedia/player_framework/native_avformat.h>
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <cstring>
#include <deque>
#include <mutex>

namespace fvp::live {
/// Sends complete compressed access units to an OpenHarmony hardware Surface decoder.
class OhDecoder final : public Decoder {
public:
    /// Binds the decoder to the platform texture owner's native window.
    OhDecoder(int64_t handle, OHNativeWindow* window, int width, int height)
        : handle_(handle), window_(window), width_(width), height_(height) {}
    /// Drains native callbacks before their state is destroyed.
    ~OhDecoder() override {
        if (codec_) { OH_VideoDecoder_Stop(codec_); OH_VideoDecoder_Destroy(codec_); }
    }
    /// Requires the platform's hardware AVC capability and enables low latency.
    bool open() override {
        auto capability = OH_AVCodec_GetCapabilityByCategory("video/avc", false, HARDWARE);
        if (!capability) return false;
        codec_ = OH_VideoDecoder_CreateByName(OH_AVCapability_GetName(capability));
        if (!codec_) return false;
        OH_AVCodecCallback callbacks{error, changed, input, output};
        if (OH_VideoDecoder_RegisterCallback(codec_, callbacks, this) != AV_ERR_OK) return false;
        auto format = OH_AVFormat_Create();
        OH_AVFormat_SetIntValue(format, OH_MD_KEY_WIDTH, width_);
        OH_AVFormat_SetIntValue(format, OH_MD_KEY_HEIGHT, height_);
        OH_AVFormat_SetIntValue(format, OH_MD_KEY_VIDEO_ENABLE_LOW_LATENCY, 1);
        const auto result = OH_VideoDecoder_Configure(codec_, format);
        OH_AVFormat_Destroy(format);
        return result == AV_ERR_OK && OH_VideoDecoder_SetSurface(codec_, window_) == AV_ERR_OK &&
               OH_VideoDecoder_Prepare(codec_) == AV_ERR_OK && OH_VideoDecoder_Start(codec_) == AV_ERR_OK;
    }
    /// Copies only compressed bytes into a codec-owned input buffer.
    bool decode(const uint8_t* data, size_t size, int64_t pts, bool key) override {
        Slot slot{};
        {
            std::unique_lock lock(mutex_);
            if (!ready_.wait_for(lock, std::chrono::milliseconds(100), [this] { return failed_ || !inputs_.empty(); }) || failed_)
                return false;
            slot = inputs_.front(); inputs_.pop_front();
        }
        if (OH_AVBuffer_GetCapacity(slot.buffer) < int32_t(size)) return false;
        auto destination = OH_AVBuffer_GetAddr(slot.buffer);
        if (!destination) return false;
        memcpy(destination, data, size);
        OH_AVCodecBufferAttr attributes{};
        attributes.pts = pts;
        attributes.size = int32_t(size);
        attributes.flags = key ? AVCODEC_BUFFER_FLAGS_SYNC_FRAME : AVCODEC_BUFFER_FLAGS_NONE;
        return OH_AVBuffer_SetBufferAttr(slot.buffer, &attributes) == AV_ERR_OK &&
               OH_VideoDecoder_PushInputBuffer(codec_, slot.index) == AV_ERR_OK;
    }
    /// Clears codec references and refreshes input-buffer ownership before a new IDR.
    bool reset() override {
        if (OH_VideoDecoder_Flush(codec_) != AV_ERR_OK) return false;
        { std::lock_guard lock(mutex_); inputs_.clear(); }
        return OH_VideoDecoder_Start(codec_) == AV_ERR_OK;
    }
    /// Propagates asynchronous hardware failures to the owner.
    bool poll() override { return !failed_; }
    /// Identifies the direct native Surface path.
    const char* name() const override { return "OpenHarmony hardware Surface (direct AU)"; }
private:
    struct Slot { uint32_t index; OH_AVBuffer* buffer; };
    /// Makes codec errors visible to both the worker and any input wait.
    static void error(OH_AVCodec*, int32_t, void* context) {
        auto self = static_cast<OhDecoder*>(context);
        self->failed_ = true; self->ready_.notify_all();
    }
    /// Leaves output geometry to the native Surface compositor.
    static void changed(OH_AVCodec*, OH_AVFormat*, void*) {}
    /// Transfers available input slots to the single decoder worker.
    static void input(OH_AVCodec*, uint32_t index, OH_AVBuffer* buffer, void* context) {
        auto self = static_cast<OhDecoder*>(context);
        std::lock_guard lock(self->mutex_);
        self->inputs_.push_back({index, buffer}); self->ready_.notify_one();
    }
    /// Renders ready pictures immediately without a secondary playback timer.
    static void output(OH_AVCodec* codec, uint32_t index, OH_AVBuffer* buffer, void* context) {
        auto self = static_cast<OhDecoder*>(context);
        OH_AVCodecBufferAttr attributes{};
        if (OH_AVBuffer_GetBufferAttr(buffer, &attributes) != AV_ERR_OK ||
            OH_VideoDecoder_RenderOutputBuffer(codec, index) != AV_ERR_OK) {
            self->failed_ = true; return;
        }
        presented(self->handle_, attributes.pts);
    }
    int64_t handle_;
    OHNativeWindow* window_;
    int width_, height_;
    OH_AVCodec* codec_ = nullptr;
    std::mutex mutex_;
    std::condition_variable ready_;
    std::deque<Slot> inputs_;
    std::atomic<bool> failed_{false};
};
}
