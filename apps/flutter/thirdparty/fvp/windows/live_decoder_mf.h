#pragma once
#include "../lib/src/live_decoder.h"
#include <d3d11.h>
#include <mfapi.h>
#include <mferror.h>
#include <mfidl.h>
#include <mftransform.h>
#include <codecapi.h>
#include <wmcodecdsp.h>
#include <wrl/client.h>
#include <functional>

#pragma comment(lib, "mfplat.lib")
#pragma comment(lib, "mfuuid.lib")
#pragma comment(lib, "wmcodecdspuuid.lib")
#pragma comment(lib, "ole32.lib")

namespace fvp::live {
using Microsoft::WRL::ComPtr;
/// Separates a decoded picture from successful admission to the raster pacing queue.
enum class FrameSubmission { Failed, Coalesced, Queued };
/// Decodes complete H.264 access units into DXGI surfaces on the Flutter adapter.
class MfDecoder final : public Decoder {
public:
    /// Retains the render device and a synchronous GPU presentation callback.
    MfDecoder(int64_t handle, ID3D11Device* device, int width, int height,
              std::function<FrameSubmission(IMFSample*)> output)
        : handle_(handle), device_(device), width_(width), height_(height), output_(std::move(output)) {}
    /// Tears down Media Foundation and COM on the decoder's worker thread.
    ~MfDecoder() override {
        if (codec_) codec_->ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
        codec_.Reset();
        manager_.Reset();
        if (mfStarted_) MFShutdown();
        if (comStarted_) CoUninitialize();
    }
    /// Requires DXVA decoding and low latency without a software decoding alternative.
    bool open() override {
        const auto com = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
        if (FAILED(com)) return false;
        comStarted_ = true;
        if (FAILED(MFStartup(MF_VERSION, MFSTARTUP_LITE))) return false;
        mfStarted_ = true;
        if (FAILED(CoCreateInstance(CLSID_CMSH264DecoderMFT, nullptr, CLSCTX_INPROC_SERVER,
                                    IID_PPV_ARGS(&codec_)))) return false;
        ComPtr<IMFAttributes> attributes;
        if (FAILED(codec_->GetAttributes(&attributes))) return false;
        UINT32 aware = 0;
        if (FAILED(attributes->GetUINT32(MF_SA_D3D11_AWARE, &aware)) || !aware) return false;
        if (FAILED(attributes->SetUINT32(MF_LOW_LATENCY, TRUE))) return false;
        ComPtr<ICodecAPI> api;
        if (FAILED(codec_.As(&api))) return false;
        VARIANT latency{};
        // The decoder's AVLowLatencyMode property takes a DWORD, not VARIANT_BOOL.
        latency.vt = VT_UI4;
        latency.ulVal = TRUE;
        if (FAILED(api->SetValue(&CODECAPI_AVLowLatencyMode, &latency))) return false;
        UINT token = 0;
        if (FAILED(MFCreateDXGIDeviceManager(&token, &manager_)) ||
            FAILED(manager_->ResetDevice(device_.Get(), token)) ||
            FAILED(codec_->ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, ULONG_PTR(manager_.Get())))) return false;
        ComPtr<IMFMediaType> input;
        if (FAILED(MFCreateMediaType(&input)) ||
            FAILED(input->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Video)) ||
            FAILED(input->SetGUID(MF_MT_SUBTYPE, MFVideoFormat_H264)) ||
            FAILED(MFSetAttributeSize(input.Get(), MF_MT_FRAME_SIZE, width_, height_)) ||
            FAILED(input->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive)) ||
            FAILED(codec_->SetInputType(0, input.Get(), 0)) || !outputType()) return false;
        return SUCCEEDED(codec_->ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)) &&
               SUCCEEDED(codec_->ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0));
    }
    /// Feeds one already delimited Annex-B frame, preserving its source timestamp.
    bool decode(const uint8_t* data, size_t size, int64_t pts, bool key) override {
        ComPtr<IMFSample> sample;
        ComPtr<IMFMediaBuffer> buffer;
        if (FAILED(MFCreateSample(&sample)) || FAILED(MFCreateMemoryBuffer(DWORD(size), &buffer))) return false;
        BYTE* destination = nullptr;
        if (FAILED(buffer->Lock(&destination, nullptr, nullptr))) return false;
        memcpy(destination, data, size);
        buffer->Unlock();
        if (FAILED(buffer->SetCurrentLength(DWORD(size))) || FAILED(sample->AddBuffer(buffer.Get())) ||
            FAILED(sample->SetSampleTime(pts * 10)) ||
            FAILED(sample->SetUINT32(MFSampleExtension_CleanPoint, key))) return false;
        auto result = codec_->ProcessInput(0, sample.Get(), 0);
        if (result == MF_E_NOTACCEPTING) {
            if (!poll()) return false;
            result = codec_->ProcessInput(0, sample.Get(), 0);
        }
        return SUCCEEDED(result) && poll();
    }
    /// Flushes reference pictures before accepting a replacement key frame.
    bool reset() override {
        return SUCCEEDED(codec_->ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0)) &&
               SUCCEEDED(codec_->ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0));
    }
    /// Drains every available DXGI sample and presents it immediately.
    bool poll() override {
        for (;;) {
            MFT_OUTPUT_DATA_BUFFER output{};
            DWORD status = 0;
            const auto result = codec_->ProcessOutput(0, 1, &output, &status);
            ComPtr<IMFSample> sample;
            sample.Attach(output.pSample);
            if (output.pEvents) output.pEvents->Release();
            if (result == MF_E_TRANSFORM_NEED_MORE_INPUT) return true;
            if (result == MF_E_TRANSFORM_STREAM_CHANGE) {
                if (!outputType()) return false;
                continue;
            }
            if (FAILED(result) || !sample) return false;
            LONGLONG time = 0;
            if (FAILED(sample->GetSampleTime(&time))) return false;
            const auto submission = output_(sample.Get());
            if (submission == FrameSubmission::Failed) return false;
            presented(handle_, time / 10, submission == FrameSubmission::Queued);
        }
    }
    /// Identifies the required hardware decoder and presentation route.
    const char* name() const override { return "Media Foundation DXVA/D3D11 (direct AU)"; }
private:
    /// Negotiates NV12 DXGI output, including changes signaled by an SPS.
    bool outputType() {
        for (DWORD index = 0;; ++index) {
            ComPtr<IMFMediaType> type;
            if (FAILED(codec_->GetOutputAvailableType(0, index, &type))) return false;
            GUID subtype{};
            if (SUCCEEDED(type->GetGUID(MF_MT_SUBTYPE, &subtype)) && subtype == MFVideoFormat_NV12)
            {
                if (FAILED(codec_->SetOutputType(0, type.Get(), 0))) return false;
                MFT_OUTPUT_STREAM_INFO info{};
                return SUCCEEDED(codec_->GetOutputStreamInfo(0, &info)) &&
                       (info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES);
            }
        }
    }
    int64_t handle_;
    ComPtr<ID3D11Device> device_;
    ComPtr<IMFTransform> codec_;
    ComPtr<IMFDXGIDeviceManager> manager_;
    int width_, height_;
    std::function<FrameSubmission(IMFSample*)> output_;
    bool comStarted_ = false, mfStarted_ = false;
};
}
