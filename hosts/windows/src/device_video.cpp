// Native WGC -> D3D11 NV12 -> hardware Media Foundation H.264 access units.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <d3d11.h>
#include <dwmapi.h>
#pragma comment(lib, "dwmapi.lib")
#include <d3d10.h>
#include <dxgi1_2.h>
#include <mfapi.h>
#include <mfidl.h>
#include <mftransform.h>
#include <mferror.h>
#include <codecapi.h>
#include <wmcodecdsp.h>
#include <windows.graphics.capture.interop.h>
#include <windows.graphics.directx.direct3d11.interop.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.Data.Json.h>
#include <winrt/Windows.Graphics.Capture.h>
#include <winrt/Windows.Graphics.DirectX.Direct3D11.h>
#include <io.h>
#include <fcntl.h>
#include <algorithm>
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <cstdio>
#include <deque>
#include <iostream>
#include <mutex>
#include <memory>
#include <thread>
#include <vector>
#include <string>
#include <utility>
#include <optional>

using namespace winrt;
using namespace winrt::Windows::Data::Json;
using namespace winrt::Windows::Graphics::Capture;
using namespace winrt::Windows::Graphics::DirectX;
using namespace winrt::Windows::Graphics::DirectX::Direct3D11;
using namespace std::chrono_literals;

/// Resolves the exact display device name returned by the Host inventory.
static BOOL CALLBACK findDisplay(HMONITOR monitor, HDC, LPRECT, LPARAM value) {
    auto& selection = *reinterpret_cast<std::pair<std::wstring, HMONITOR>*>(value);
    MONITORINFOEXW info{}; info.cbSize = sizeof(info);
    if (!GetMonitorInfoW(monitor, reinterpret_cast<MONITORINFO*>(&info))) return TRUE;
    if (selection.first == info.szDevice) { selection.second = monitor; return FALSE; }
    return TRUE;
}

/// Reads an explicitly required unsigned JSON field.
static uint32_t number(JsonObject const& object, wchar_t const* name) {
    double value = object.GetNamedNumber(name);
    if (value < 0 || value > UINT32_MAX) throw hresult_invalid_argument(L"Invalid native video option");
    return static_cast<uint32_t>(value);
}

/// Retains one complete H.264 access unit and its encoder timestamp.
struct Packet { std::vector<uint8_t> data; uint64_t pts, sequence; bool key; std::chrono::steady_clock::time_point queuedAt = std::chrono::steady_clock::now(); };

/// Retains a cursor update independently of compressed frame credits.
struct CursorUpdate {
    uint64_t revision = 0;
    int32_t x = 0, y = 0;
    uint32_t width = 0, height = 0, hotspotX = 0, hotspotY = 0;
    bool visible = false;
    std::vector<uint8_t> rgba;
};

/// Moves encoded allocations out of the capture lock before any pipe I/O.
struct VideoBatch {
    std::deque<Packet> packets;
    uint32_t sourceWidth, sourceHeight;
    uint64_t epoch;
    std::optional<CursorUpdate> cursor;
};

/// Writes a fixed-width integer independently of native struct padding.
static void writeInteger(uint64_t value, size_t size) {
    char bytes[8];
    for (size_t index = 0; index < size; ++index) bytes[index] = static_cast<char>(value >> (index * 8));
    std::cout.write(bytes, size);
}

/// Starts one bounded, versioned native video response.
static std::mutex videoOutputMutex;

/// Writes a versioned binary envelope header.
static void writeHeader(uint32_t kind, uint32_t length) {
    std::cout.write("ODV2", 4); writeInteger(kind, 4); writeInteger(length, 4);
}

/// Sends only small control metadata as UTF-8 JSON inside the binary framing.
static void writeControl(JsonObject const& reply) {
    std::lock_guard outputLock(videoOutputMutex);
    auto bytes = to_string(reply.Stringify());
    writeHeader(0, static_cast<uint32_t>(bytes.size()));
    std::cout.write(bytes.data(), bytes.size()); std::cout.flush();
}

/// Writes access units directly from their encoder-owned allocations without base64 or JSON.
static void writeBatch(VideoBatch const& batch) {
    std::lock_guard outputLock(videoOutputMutex);
    if (batch.cursor) {
        auto const& cursor = *batch.cursor;
        writeHeader(2, 64 + static_cast<uint32_t>(cursor.rgba.size()));
        writeInteger(batch.sourceWidth, 4); writeInteger(batch.sourceHeight, 4);
        writeInteger(batch.epoch, 8); writeInteger(0, 4); writeInteger(0, 4);
        writeInteger(cursor.revision, 8); writeInteger(static_cast<uint32_t>(cursor.x), 4); writeInteger(static_cast<uint32_t>(cursor.y), 4);
        writeInteger(cursor.width, 4); writeInteger(cursor.height, 4); writeInteger(cursor.hotspotX, 4); writeInteger(cursor.hotspotY, 4);
        writeInteger(cursor.visible, 4); writeInteger(cursor.rgba.size(), 4);
        std::cout.write(reinterpret_cast<char const*>(cursor.rgba.data()), cursor.rgba.size());
        std::cout.flush(); return;
    }
    uint32_t length = 24;
    for (auto const& packet : batch.packets) length += 24 + static_cast<uint32_t>(packet.data.size());
    writeHeader(1, length);
    writeInteger(batch.sourceWidth, 4); writeInteger(batch.sourceHeight, 4);
    writeInteger(batch.epoch, 8); writeInteger(0, 4); writeInteger(batch.packets.size(), 4);
    for (auto const& packet : batch.packets) {
        writeInteger(packet.sequence, 8); writeInteger(packet.pts, 8);
        writeInteger(packet.key ? 1 : 0, 4); writeInteger(packet.data.size(), 4);
        std::cout.write(reinterpret_cast<char const*>(packet.data.data()), packet.data.size());
    }
    std::cout.flush();
}

/// Transfers hardware encoder notifications without polling the driver on the capture thread.
struct EncoderEvents : implements<EncoderEvents, IMFAsyncCallback> {
    com_ptr<IMFMediaEventGenerator> generator;
    std::mutex mutex;
    std::deque<std::pair<MediaEventType, HRESULT>> queue;
    std::atomic<bool> stopped{false};
    HRESULT failure = S_OK;
    winrt::handle ready{CreateEventW(nullptr, FALSE, FALSE, nullptr)};

    /// Retains the generator and creates a session-owned notification signal.
    explicit EncoderEvents(com_ptr<IMFMediaEventGenerator> source) : generator(std::move(source)) {
        if (!ready) throw hresult_error(HRESULT_FROM_WIN32(GetLastError()));
    }

    /// Uses the standard Media Foundation callback work queue.
    HRESULT STDMETHODCALLTYPE GetParameters(DWORD*, DWORD*) noexcept override { return E_NOTIMPL; }

    /// Publishes only event metadata; GPU conversion and codec output stay on their owner.
    HRESULT STDMETHODCALLTYPE Invoke(IMFAsyncResult* result) noexcept override {
        try {
            com_ptr<IMFMediaEvent> event;
            auto hr = generator->EndGetEvent(result, event.put());
            MediaEventType type = MEUnknown;
            HRESULT status = S_OK;
            if (SUCCEEDED(hr)) hr = event->GetType(&type);
            if (SUCCEEDED(hr)) hr = event->GetStatus(&status);
            {
                std::lock_guard lock(mutex);
                if (FAILED(hr)) failure = hr;
                else if (queue.size() >= 64) failure = E_UNEXPECTED;
                else queue.emplace_back(type, status);
            }
            SetEvent(ready.get());
            if (!stopped.load()) {
                hr = generator->BeginGetEvent(this, nullptr);
                if (FAILED(hr)) {
                    std::lock_guard lock(mutex);
                    failure = hr;
                    SetEvent(ready.get());
                }
            }
        } catch (...) {
            std::lock_guard lock(mutex);
            failure = E_OUTOFMEMORY;
            SetEvent(ready.get());
        }
        return S_OK;
    }

    /// Releases the notification lock before any driver or graphics calls.
    std::deque<std::pair<MediaEventType, HRESULT>> take() {
        std::lock_guard lock(mutex);
        check_hresult(failure);
        std::deque<std::pair<MediaEventType, HRESULT>> result;
        result.swap(queue);
        return result;
    }
};

/// Reads the active Windows input desktop name, including Winlogon while locked.
static std::wstring readInputDesktopName() {
    HDESK desktop = OpenInputDesktop(0, FALSE, DESKTOP_READOBJECTS);
    if (!desktop) throw hresult_error(HRESULT_FROM_WIN32(GetLastError()),
        L"Windows denied access to the active input desktop; grant administrator authorization for the lock screen");
    wchar_t name[256]{}; DWORD needed = 0;
    if (!GetUserObjectInformationW(desktop, UOI_NAME, name, sizeof(name), &needed)) {
        const DWORD error = GetLastError(); CloseDesktop(desktop);
        throw hresult_error(HRESULT_FROM_WIN32(error));
    }
    CloseDesktop(desktop);
    return name;
}

/// Owns the native graphics device, capture pool and hardware encoder as one session.
class DeviceVideo : public std::enable_shared_from_this<DeviceVideo> {
    com_ptr<ID3D11Device> device;
    com_ptr<ID3D11DeviceContext> context;
    com_ptr<ID3D11VideoDevice> videoDevice;
    com_ptr<ID3D11VideoContext> videoContext;
    com_ptr<ID3D11VideoProcessorEnumerator> processorEnum;
    com_ptr<ID3D11VideoProcessor> processor;
    struct OutputView { com_ptr<ID3D11Texture2D> texture; UINT subresource; com_ptr<ID3D11VideoProcessorOutputView> view; };
    std::vector<OutputView> outputViews;
    com_ptr<IMFDXGIDeviceManager> manager;
    com_ptr<IMFVideoSampleAllocatorEx> allocator;
    com_ptr<IMFTransform> encoder;
    com_ptr<EncoderEvents> encoderEvents;
    com_ptr<IMFShutdown> encoderShutdown;
    com_ptr<ICodecAPI> codec;
    bool gdiCapture = false;
    HDESK captureDesktop = nullptr;
    std::wstring captureDesktopName;
    com_ptr<ID3D11Texture2D> gdiTexture;
    GraphicsCaptureItem item{nullptr};
    Direct3D11CaptureFramePool pool{nullptr};
    GraphicsCaptureSession capture{nullptr};
    std::mutex outputMutex;
    std::condition_variable outputReady;
    std::deque<Packet> output;
    std::jthread worker;
    HANDLE pacingTimer = nullptr;
    std::shared_ptr<winrt::handle> frameReady;
    event_token frameReadyToken{};
    std::string failure;
    hstring sessionId, encoderName;
    uint32_t sourceWidth = 0, sourceHeight = 0, width = 0, height = 0;
    std::atomic<uint32_t> fps{30}, bitrate{4000};
    std::atomic<bool> forceKey{false}, paused{true};
    unsigned pendingInputs = 0;
    std::atomic<bool> stopping{false};
    std::atomic<int64_t> lastReadMs{0};
    event_token closedToken{};
    uint64_t sequence = 0, epoch = 1;
    size_t queuedBytes = 0;
    bool awaitingKey = true;
    HWND cursorWindow = nullptr;
    RECT captureBounds{};
    HCURSOR cursorHandle = nullptr;
    CursorUpdate lastCursor;
    bool cursorInitialized = false;
    std::optional<CursorUpdate> pendingCursor;

    /// Configures one native codec property without hiding a rejected configuration.
    void property(GUID const& name, uint32_t value) {
        VARIANT variant{}; variant.vt = VT_UI4; variant.ulVal = value;
        check_hresult(codec->SetValue(&name, &variant));
    }

    /// Attaches this capture thread to the active input desktop, switching when Windows locks or unlocks.
    void syncInputDesktop() {
        const auto name = readInputDesktopName();
        if (name == captureDesktopName && captureDesktop) return;
        HDESK desktop = OpenInputDesktop(0, FALSE, GENERIC_ALL);
        if (!desktop) throw hresult_error(HRESULT_FROM_WIN32(GetLastError()),
            L"Windows denied access to the active input desktop; grant administrator authorization for the lock screen");
        if (!SetThreadDesktop(desktop)) {
            const DWORD error = GetLastError(); CloseDesktop(desktop);
            throw hresult_error(HRESULT_FROM_WIN32(error), L"Cannot attach capture to the active input desktop");
        }
        if (captureDesktop) CloseDesktop(captureDesktop);
        captureDesktop = desktop;
        captureDesktopName = name;
    }

    /// Creates the BGRA desktop surface uploaded by GDI capture on the shared graphics device.
    void createGdiTexture() {
        D3D11_TEXTURE2D_DESC desc{};
        desc.Width = sourceWidth; desc.Height = sourceHeight; desc.MipLevels = 1; desc.ArraySize = 1;
        desc.Format = DXGI_FORMAT_B8G8R8A8_UNORM; desc.SampleDesc = {1, 0};
        desc.Usage = D3D11_USAGE_DEFAULT;
        desc.BindFlags = D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET;
        check_hresult(device->CreateTexture2D(&desc, nullptr, gdiTexture.put()));
    }

    /// Copies the active desktop, including the lock screen, into the shared GPU texture.
    com_ptr<IMFSample> captureDesktopFrame(uint64_t pts) {
        HDC screen = GetDC(nullptr);
        if (!screen) throw hresult_error(HRESULT_FROM_WIN32(GetLastError()), L"Cannot read the active Windows desktop");
        HDC memory = CreateCompatibleDC(screen);
        BITMAPINFO format{}; format.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
        format.bmiHeader.biWidth = static_cast<LONG>(sourceWidth);
        format.bmiHeader.biHeight = -static_cast<LONG>(sourceHeight);
        format.bmiHeader.biPlanes = 1; format.bmiHeader.biBitCount = 32; format.bmiHeader.biCompression = BI_RGB;
        void* pixels = nullptr;
        HBITMAP bitmap = memory ? CreateDIBSection(memory, &format, DIB_RGB_COLORS, &pixels, nullptr, 0) : nullptr;
        if (!memory || !bitmap) {
            const DWORD error = GetLastError();
            if (bitmap) DeleteObject(bitmap);
            if (memory) DeleteDC(memory);
            ReleaseDC(nullptr, screen);
            throw hresult_error(HRESULT_FROM_WIN32(error), L"Cannot allocate the desktop capture surface");
        }
        auto previous = SelectObject(memory, bitmap);
        const BOOL copied = BitBlt(memory, 0, 0, static_cast<int>(sourceWidth), static_cast<int>(sourceHeight),
            screen, captureBounds.left, captureBounds.top, SRCCOPY | CAPTUREBLT);
        const DWORD error = copied ? ERROR_SUCCESS : GetLastError();
        if (copied) context->UpdateSubresource(gdiTexture.get(), 0, nullptr, pixels, sourceWidth * 4, 0);
        SelectObject(memory, previous); DeleteObject(bitmap); DeleteDC(memory); ReleaseDC(nullptr, screen);
        if (!copied) throw hresult_error(HRESULT_FROM_WIN32(error), L"Cannot copy the active Windows desktop");
        return convert(gdiTexture.get(), pts);
    }

    /// Moves a live WGC session onto GDI capture when Windows switches to the secure desktop.
    void switchToGdiCapture() {
        try { if (item) item.Closed(closedToken); } catch (hresult_error const&) {}
        if (capture) { try { capture.Close(); } catch (hresult_error const&) {} capture = nullptr; }
        if (pool) { pool.FrameArrived(frameReadyToken); pool.Close(); pool = nullptr; }
        item = nullptr;
        gdiCapture = true;
        syncInputDesktop();
        createGdiTexture();
    }

    /// Creates the hardware encoder on the same DXGI adapter as capture and conversion.
    void createEncoder(uint32_t rate) {
        com_ptr<IDXGIDevice> dxgi = device.as<IDXGIDevice>();
        com_ptr<IDXGIAdapter> adapter;
        check_hresult(dxgi->GetAdapter(adapter.put()));
        DXGI_ADAPTER_DESC description{};
        check_hresult(adapter->GetDesc(&description));
        com_ptr<IMFAttributes> enumeration;
        check_hresult(MFCreateAttributes(enumeration.put(), 1));
        check_hresult(enumeration->SetBlob(MFT_ENUM_ADAPTER_LUID,
            reinterpret_cast<BYTE const*>(&description.AdapterLuid), sizeof(LUID)));
        MFT_REGISTER_TYPE_INFO inputType{MFMediaType_Video, MFVideoFormat_NV12};
        MFT_REGISTER_TYPE_INFO outputType{MFMediaType_Video, MFVideoFormat_H264};
        IMFActivate** activations = nullptr; UINT32 count = 0;
        check_hresult(MFTEnum2(MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
                              &inputType, &outputType, enumeration.get(), &activations, &count));
        if (!count) throw hresult_error(E_NOTIMPL, L"No hardware H.264 encoder is available on the capture GPU");
        com_ptr<IMFActivate> activation; activation.attach(activations[0]);
        for (UINT32 index = 1; index < count; ++index) activations[index]->Release();
        CoTaskMemFree(activations);
        wchar_t* name = nullptr; UINT32 length = 0;
        check_hresult(activation->GetAllocatedString(MFT_FRIENDLY_NAME_Attribute, &name, &length));
        encoderName = hstring(name, length); CoTaskMemFree(name);
        check_hresult(activation->ActivateObject(__uuidof(IMFTransform), encoder.put_void()));
        auto attributes = com_ptr<IMFAttributes>{};
        check_hresult(encoder->GetAttributes(attributes.put()));
        check_hresult(attributes->SetUINT32(MF_TRANSFORM_ASYNC_UNLOCK, TRUE));
        UINT aware = 0;
        check_hresult(attributes->GetUINT32(MF_SA_D3D11_AWARE, &aware));
        if (!aware) throw hresult_error(E_NOTIMPL, L"The hardware encoder does not accept D3D11 surfaces");
        check_hresult(attributes->SetUINT32(MF_LOW_LATENCY, TRUE));
        check_hresult(encoder->ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, reinterpret_cast<ULONG_PTR>(manager.get())));
        codec = encoder.as<ICodecAPI>();
        VARIANT lowLatency{}; lowLatency.vt = VT_BOOL; lowLatency.boolVal = VARIANT_TRUE;
        check_hresult(codec->SetValue(&CODECAPI_AVLowLatencyMode, &lowLatency));
        property(CODECAPI_AVEncCommonRateControlMode, eAVEncCommonRateControlMode_CBR);
        property(CODECAPI_AVEncCommonMeanBitRate, rate * 1000);
        com_ptr<IMFMediaType> encoded;
        check_hresult(MFCreateMediaType(encoded.put()));
        check_hresult(encoded->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Video));
        check_hresult(encoded->SetGUID(MF_MT_SUBTYPE, MFVideoFormat_H264));
        check_hresult(encoded->SetUINT32(MF_MT_AVG_BITRATE, rate * 1000));
        check_hresult(encoded->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive));
        // AVC Baseline forbids B pictures, including on hardware that has no B-picture CodecAPI.
        check_hresult(encoded->SetUINT32(MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Base));
        check_hresult(encoded->SetUINT32(MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235));
        check_hresult(encoded->SetUINT32(MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709));
        check_hresult(encoded->SetUINT32(MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709));
        check_hresult(encoded->SetUINT32(MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709));
        check_hresult(MFSetAttributeSize(encoded.get(), MF_MT_FRAME_SIZE, width, height));
        check_hresult(MFSetAttributeRatio(encoded.get(), MF_MT_FRAME_RATE, fps.load(), 1));
        check_hresult(MFSetAttributeRatio(encoded.get(), MF_MT_PIXEL_ASPECT_RATIO, 1, 1));
        check_hresult(encoder->SetOutputType(0, encoded.get(), 0));
        com_ptr<IMFMediaType> raw;
        check_hresult(MFCreateMediaType(raw.put()));
        check_hresult(encoded->CopyAllItems(raw.get()));
        check_hresult(raw->SetGUID(MF_MT_SUBTYPE, MFVideoFormat_NV12));
        check_hresult(encoder->SetInputType(0, raw.get(), 0));
        property(CODECAPI_AVEncMPVGOPSize, fps.load() * 2);
        // HRD control is a declared CodecAPI capability; unsupported hardware exposes no HRD knob.
        const auto hrdSupport = codec->IsSupported(&CODECAPI_AVEncCommonBufferSize);
        if (hrdSupport == S_OK) {
            VARIANT minimum{}, maximum{}, step{};
            const auto range = codec->GetParameterRange(&CODECAPI_AVEncCommonBufferSize, &minimum, &maximum, &step);
            if (SUCCEEDED(range)) {
                if (minimum.vt != VT_UI4 || maximum.vt != VT_UI4 || step.vt != VT_UI4)
                    throw hresult_error(E_NOTIMPL, L"The hardware encoder did not expose an unsigned HRD range");
                auto hrd = std::clamp<uint32_t>(rate * 1000 / (8 * fps.load()), minimum.ulVal, maximum.ulVal);
                if (step.ulVal) hrd = minimum.ulVal + (hrd - minimum.ulVal) / step.ulVal * step.ulVal;
                property(CODECAPI_AVEncCommonBufferSize, hrd);
                std::cerr << "Video encoder: CBR, H.264 HRD bytes=" << hrd << std::endl;
            } else if (range == E_NOTIMPL) {
                std::cerr << "Video encoder: CBR; hardware exposes no configurable HRD range" << std::endl;
            } else check_hresult(range);
            VariantClear(&minimum); VariantClear(&maximum); VariantClear(&step);
        } else if (hrdSupport == S_FALSE || hrdSupport == E_NOTIMPL) {
            std::cerr << "Video encoder: CBR; hardware exposes no HRD control" << std::endl;
        } else check_hresult(hrdSupport);
        check_hresult(MFCreateVideoSampleAllocatorEx(__uuidof(IMFVideoSampleAllocatorEx), allocator.put_void()));
        check_hresult(allocator->SetDirectXManager(manager.get()));
        com_ptr<IMFAttributes> allocation;
        check_hresult(MFCreateAttributes(allocation.put(), 2));
        check_hresult(allocation->SetUINT32(MF_SA_D3D11_BINDFLAGS, D3D11_BIND_RENDER_TARGET));
        check_hresult(allocator->InitializeSampleAllocatorEx(4, 8, allocation.get(), raw.get()));
        encoderShutdown = encoder.as<IMFShutdown>();
        encoderEvents = make_self<EncoderEvents>(encoder.as<IMFMediaEventGenerator>());
        check_hresult(encoderEvents->generator->BeginGetEvent(encoderEvents.get(), nullptr));
        check_hresult(encoder->ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0));
        check_hresult(encoder->ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0));
    }

    /// Scales and converts BGRA to an allocator-owned NV12 surface entirely on the GPU.
    com_ptr<IMFSample> convert(ID3D11Texture2D* texture, uint64_t pts) {
        com_ptr<IMFSample> sample;
        check_hresult(allocator->AllocateSample(sample.put()));
        com_ptr<IMFMediaBuffer> buffer;
        check_hresult(sample->GetBufferByIndex(0, buffer.put()));
        com_ptr<ID3D11Texture2D> destination;
        check_hresult(buffer.as<IMFDXGIBuffer>()->GetResource(__uuidof(ID3D11Texture2D), destination.put_void()));
        UINT subresource = 0;
        check_hresult(buffer.as<IMFDXGIBuffer>()->GetSubresourceIndex(&subresource));
        D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC input{};
        input.ViewDimension = D3D11_VPIV_DIMENSION_TEXTURE2D;
        com_ptr<ID3D11VideoProcessorInputView> inputView;
        check_hresult(videoDevice->CreateVideoProcessorInputView(texture, processorEnum.get(), &input, inputView.put()));
        auto cached = std::find_if(outputViews.begin(), outputViews.end(), [&](auto const& entry) {
            return entry.texture.get() == destination.get() && entry.subresource == subresource;
        });
        if (cached == outputViews.end()) {
            if (outputViews.size() >= 8) throw hresult_error(E_UNEXPECTED, L"Encoder allocator exceeded its bounded surface pool");
            D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC out{};
            out.ViewDimension = D3D11_VPOV_DIMENSION_TEXTURE2DARRAY;
            out.Texture2DArray.MipSlice = 0; out.Texture2DArray.FirstArraySlice = subresource; out.Texture2DArray.ArraySize = 1;
            com_ptr<ID3D11VideoProcessorOutputView> view;
            check_hresult(videoDevice->CreateVideoProcessorOutputView(destination.get(), processorEnum.get(), &out, view.put()));
            outputViews.push_back({destination, subresource, view});
            cached = std::prev(outputViews.end());
        }
        D3D11_VIDEO_PROCESSOR_STREAM stream{}; stream.Enable = TRUE; stream.pInputSurface = inputView.get();
        check_hresult(videoContext->VideoProcessorBlt(processor.get(), cached->view.get(), 0, 1, &stream));
        check_hresult(sample->SetSampleTime(pts * 10));
        check_hresult(sample->SetSampleDuration(10000000 / fps.load()));
        return sample;
    }

    /// Drains one encoded access unit and resets dependencies before any queue overflow.
    void drain() {
        MFT_OUTPUT_STREAM_INFO info{};
        check_hresult(encoder->GetOutputStreamInfo(0, &info));
        MFT_OUTPUT_DATA_BUFFER result{}; DWORD status = 0;
        com_ptr<IMFSample> owned;
        if (!(info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES)) {
            check_hresult(MFCreateSample(owned.put()));
            com_ptr<IMFMediaBuffer> bytes;
            check_hresult(MFCreateMemoryBuffer(info.cbSize, bytes.put()));
            check_hresult(owned->AddBuffer(bytes.get())); result.pSample = owned.get();
        }
        HRESULT hr = encoder->ProcessOutput(0, 1, &result, &status);
        if (result.pEvents) result.pEvents->Release();
        if (hr == MF_E_TRANSFORM_NEED_MORE_INPUT) return;
        check_hresult(hr);
        com_ptr<IMFSample> sample;
        if (owned) sample = owned; else sample.attach(result.pSample);
        if (!sample) return;
        if (pendingInputs) --pendingInputs;
        com_ptr<IMFMediaBuffer> buffer;
        check_hresult(sample->ConvertToContiguousBuffer(buffer.put()));
        BYTE* bytes = nullptr; DWORD size = 0;
        check_hresult(buffer->Lock(&bytes, nullptr, &size));
        std::vector<uint8_t> data(bytes, bytes + size);
        check_hresult(buffer->Unlock());
        UINT32 key = 0; sample->GetUINT32(MFSampleExtension_CleanPoint, &key);
        LONGLONG pts = 0; check_hresult(sample->GetSampleTime(&pts));
        std::lock_guard lock(outputMutex);
        if (output.size() >= 3 || queuedBytes + data.size() > 8 * 1024 * 1024) {
            output.clear(); queuedBytes = 0; awaitingKey = true; forceKey = true; ++epoch;
        }
        if (awaitingKey && !key) return;
        if (key) awaitingKey = false;
        queuedBytes += data.size();
        output.push_back({std::move(data), static_cast<uint64_t>(pts / 10), ++sequence, key != 0});
        outputReady.notify_one();
    }

    /// Samples the real system cursor for every viewer, independently of input ownership.
    void sampleCursor() {
        CURSORINFO info{}; info.cbSize = sizeof(info);
        if (!GetCursorInfo(&info)) throw hresult_error(HRESULT_FROM_WIN32(GetLastError()));
        RECT bounds = captureBounds;
        if (cursorWindow) {
            check_hresult(DwmGetWindowAttribute(cursorWindow, DWMWA_EXTENDED_FRAME_BOUNDS, &bounds, sizeof(bounds)));
        }
        CursorUpdate value = lastCursor;
        value.x = info.ptScreenPos.x - bounds.left; value.y = info.ptScreenPos.y - bounds.top;
        value.visible = (!cursorWindow || GetAncestor(WindowFromPoint(info.ptScreenPos), GA_ROOT) == GetAncestor(cursorWindow, GA_ROOT)) && (info.flags & CURSOR_SHOWING) && value.x >= 0 && value.y >= 0 && value.x < static_cast<int>(sourceWidth) && value.y < static_cast<int>(sourceHeight);
        const bool shapeChanged = info.hCursor && (info.hCursor != cursorHandle || !cursorInitialized);
        if (shapeChanged) {
            ICONINFO icon{};
            if (!GetIconInfo(info.hCursor, &icon)) throw hresult_error(HRESULT_FROM_WIN32(GetLastError()));
            BITMAP bitmap{}; GetObjectW(icon.hbmColor ? icon.hbmColor : icon.hbmMask, sizeof(bitmap), &bitmap);
            value.width = bitmap.bmWidth; value.height = icon.hbmColor ? bitmap.bmHeight : bitmap.bmHeight / 2;
            value.hotspotX = icon.xHotspot; value.hotspotY = icon.yHotspot;
            if (icon.hbmColor) DeleteObject(icon.hbmColor);
            if (icon.hbmMask) DeleteObject(icon.hbmMask);
            if (!value.width || !value.height || value.width > 256 || value.height > 256)
                throw hresult_error(E_NOTIMPL, L"Cursor shape exceeds the negotiated image bounds");
            BITMAPINFO format{}; format.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
            format.bmiHeader.biWidth = value.width; format.bmiHeader.biHeight = -static_cast<LONG>(value.height);
            format.bmiHeader.biPlanes = 1; format.bmiHeader.biBitCount = 32; format.bmiHeader.biCompression = BI_RGB;
            HDC dc = CreateCompatibleDC(nullptr); void* pixels = nullptr;
            HBITMAP dib = CreateDIBSection(dc, &format, DIB_RGB_COLORS, &pixels, nullptr, 0);
            if (!dc || !dib) { if (dc) DeleteDC(dc); throw hresult_error(E_OUTOFMEMORY); }
            auto previous = SelectObject(dc, dib);
            size_t bytes = value.width * value.height * 4;
            std::memset(pixels, 0, bytes);
            bool drawn = DrawIconEx(dc, 0, 0, info.hCursor, value.width, value.height, 0, nullptr, DI_NORMAL);
            std::vector<uint8_t> black(static_cast<uint8_t*>(pixels), static_cast<uint8_t*>(pixels) + bytes);
            std::memset(pixels, 255, bytes);
            drawn = DrawIconEx(dc, 0, 0, info.hCursor, value.width, value.height, 0, nullptr, DI_NORMAL) && drawn;
            value.rgba.assign(bytes * 2, 0);
            auto white = static_cast<uint8_t*>(pixels);
            for (size_t offset = 0; offset < bytes; offset += 4) {
                // Recover straight alpha from the same native icon composited over black and white.
                const int delta = std::max({int(white[offset]) - black[offset], int(white[offset + 1]) - black[offset + 1], int(white[offset + 2]) - black[offset + 2]});
                if (delta < 0) {
                    for (int channel = 0; channel < 4; ++channel) value.rgba[bytes + offset + channel] = 255;
                    continue;
                }
                const int alpha = 255 - std::clamp(delta, 0, 255);
                for (int channel = 0; channel < 3; ++channel)
                    value.rgba[offset + channel] = alpha ? std::min(255, int(black[offset + 2 - channel]) * 255 / alpha) : 0;
                value.rgba[offset + 3] = alpha;
            }
            SelectObject(dc, previous); DeleteObject(dib); DeleteDC(dc);
            if (!drawn) throw hresult_error(E_FAIL, L"Could not rasterize the source cursor");
            cursorHandle = info.hCursor; ++value.revision;
        }
        const bool changed = !cursorInitialized || shapeChanged || value.x != lastCursor.x || value.y != lastCursor.y || value.visible != lastCursor.visible;
        if (!changed) return;
        auto shape = std::move(value.rgba);
        lastCursor = value; cursorInitialized = true;
        value.rgba = std::move(shape);
        std::lock_guard lock(outputMutex);
        // A shape must survive position coalescing until the pipe writer has taken it.
        if (!shapeChanged && pendingCursor) value.rgba = std::move(pendingCursor->rgba);
        pendingCursor = std::move(value); outputReady.notify_one();
    }

    /// Runs capture pacing and asynchronous hardware transform work outside the UI/input threads.
    void run(std::stop_token stop) {
        init_apartment(apartment_type::multi_threaded);
        if (gdiCapture) syncInputDesktop();
        auto start = std::chrono::steady_clock::now(), next = start, nextCursor = start, nextDesktopCheck = start;
        UINT inputCredits = 0; uint32_t currentBitrate = bitrate.load();
        bool expired = false;
        try {
            while (!stop.stop_requested()) {
                auto currentMs = std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now().time_since_epoch()).count();
                if (currentMs - lastReadMs.load() > 15000) throw hresult_error(E_ABORT, L"Video reader lease expired");
                for (auto const& [type, status] : encoderEvents->take()) {
                    check_hresult(status);
                    if (type == METransformNeedInput) ++inputCredits;
                    if (type == METransformHaveOutput) drain();
                }
                if (currentBitrate != bitrate.load()) { currentBitrate = bitrate.load(); property(CODECAPI_AVEncCommonMeanBitRate, currentBitrate * 1000); }
                if (forceKey.exchange(false)) property(CODECAPI_AVEncVideoForceKeyFrame, 1);
                auto now = std::chrono::steady_clock::now();
                if (now >= nextDesktopCheck) {
                    if (gdiCapture) syncInputDesktop();
                    else if (readInputDesktopName() != L"Default") switchToGdiCapture();
                    nextDesktopCheck = now + 400ms;
                }
                if (now >= nextCursor) { sampleCursor(); nextCursor = now + 16ms; }
                bool capacity;
                { std::lock_guard lock(outputMutex); capacity = output.size() + pendingInputs < 3; }
                if (!paused.load() && capacity && inputCredits && now >= next) {
                    if (gdiCapture) {
                        const uint64_t pts = std::chrono::duration_cast<std::chrono::microseconds>(now - start).count();
                        auto sample = captureDesktopFrame(pts);
                        check_hresult(encoder->ProcessInput(0, sample.get(), 0));
                        ++pendingInputs; --inputCredits;
                        const auto interval = std::chrono::microseconds(1000000 / fps.load());
                        next += interval; if (next <= now) next = now + interval;
                    } else {
                    // The encoder worker alone owns capture frames; drain stale frames at its cadence.
                    auto frame = pool.TryGetNextFrame();
                    for (unsigned pending = 1; frame && pending < 3; ++pending) {
                        auto newer = pool.TryGetNextFrame();
                        if (!newer) break;
                        frame.Close();
                        frame = std::move(newer);
                    }
                    if (frame) {
                        auto size = frame.ContentSize();
                        if (size.Width != sourceWidth || size.Height != sourceHeight) throw hresult_error(E_CHANGED_STATE, L"Surface geometry changed; reopen the video session");
                        auto access = frame.Surface().as<::Windows::Graphics::DirectX::Direct3D11::IDirect3DDxgiInterfaceAccess>();
                        com_ptr<ID3D11Texture2D> texture;
                        check_hresult(access->GetInterface(__uuidof(ID3D11Texture2D), texture.put_void()));
                        uint64_t pts = std::chrono::duration_cast<std::chrono::microseconds>(now - start).count();
                        auto sample = convert(texture.get(), pts);
                        check_hresult(encoder->ProcessInput(0, sample.get(), 0));
                        ++pendingInputs; --inputCredits; frame.Close();
                        const auto interval = std::chrono::microseconds(1000000 / fps.load());
                        next += interval;
                        if (next <= now) next = now + interval;
                    }
                    }
                }
                std::chrono::nanoseconds wait = pendingInputs ? 2ms : 4ms;
                const auto untilCapture = next - std::chrono::steady_clock::now();
                if (!paused.load() && capacity && inputCredits && untilCapture > 0ns)
                    wait = std::min(wait, std::chrono::duration_cast<std::chrono::nanoseconds>(untilCapture));
                LARGE_INTEGER due{};
                due.QuadPart = -std::chrono::duration_cast<std::chrono::nanoseconds>(wait).count() / 100;
                if (!SetWaitableTimerEx(pacingTimer, &due, 0, nullptr, nullptr, nullptr, 0))
                    throw hresult_error(HRESULT_FROM_WIN32(GetLastError()));
                HANDLE wake[] = {pacingTimer, frameReady->get(), encoderEvents->ready.get()};
                if (WaitForMultipleObjects(3, wake, FALSE, INFINITE) == WAIT_FAILED)
                    throw hresult_error(HRESULT_FROM_WIN32(GetLastError()));
            }
        } catch (hresult_error const& error) {
            expired = error.code() == E_ABORT;
            std::lock_guard lock(outputMutex); failure = to_string(error.message()); outputReady.notify_all();
        } catch (std::exception const& error) {
            std::lock_guard lock(outputMutex); failure = error.what(); outputReady.notify_all();
        }
        closeResources();
        if (expired) ExitProcess(ERROR_TIMEOUT);
    }

    /// Releases GPU and encoder allocations when a reader disappears or native capture fails.
    void closeResources() noexcept {
        stopping = true;
        try {
            if (item) item.Closed(closedToken);
            if (capture) { capture.Close(); capture = nullptr; }
            if (pool) { pool.FrameArrived(frameReadyToken); pool.Close(); pool = nullptr; }
        } catch (hresult_error const& error) { std::cerr << "Video capture cleanup: " << to_string(error.message()) << std::endl; }
        if (encoderEvents) encoderEvents->stopped = true;
        if (encoder) encoder->ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
        // Shutdown cancels the outstanding subscription and breaks the generator/callback ownership cycle.
        if (encoderShutdown) encoderShutdown->Shutdown();
        encoderEvents = nullptr; encoderShutdown = nullptr; codec = nullptr; encoder = nullptr;
        outputViews.clear();
        gdiTexture = nullptr;
        if (captureDesktop) { CloseDesktop(captureDesktop); captureDesktop = nullptr; }
        if (allocator) allocator->UninitializeSampleAllocator();
        allocator = nullptr; processor = nullptr; processorEnum = nullptr;
    }

public:
    /// Starts one primary-monitor or explicit-window capture with a verified hardware-only encoder.
    JsonObject open(JsonObject const& parameters) {
        auto config = parameters.GetNamedObject(L"config");
        fps = number(config, L"fps"); bitrate = number(config, L"bitrateKbps");
        GUID id{}; check_hresult(CoCreateGuid(&id)); wchar_t sessionIdentity[40]{}; StringFromGUID2(id, sessionIdentity, 40); sessionId = sessionIdentity;
        UINT flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
        check_hresult(D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr, flags, nullptr, 0, D3D11_SDK_VERSION, device.put(), nullptr, context.put()));
        auto multithread = context.as<ID3D10Multithread>(); multithread->SetMultithreadProtected(TRUE);
        videoDevice = device.as<ID3D11VideoDevice>(); videoContext = context.as<ID3D11VideoContext>();
        UINT token = 0; check_hresult(MFCreateDXGIDeviceManager(&token, manager.put())); check_hresult(manager->ResetDevice(device.get(), token));
        auto factory = get_activation_factory<GraphicsCaptureItem, IGraphicsCaptureItemInterop>();
        auto target = parameters.GetNamedValue(L"target_window_id");
        const auto identity = target.ValueType() == JsonValueType::Null ? std::wstring{} : std::wstring(target.GetString());
        const bool monitorTarget = target.ValueType() == JsonValueType::Null || identity.starts_with(L"display:");
        if (monitorTarget) gdiCapture = readInputDesktopName() != L"Default";
        if (monitorTarget) {
            HMONITOR monitor = nullptr;
            if (target.ValueType() == JsonValueType::Null) monitor = MonitorFromPoint(POINT{0, 0}, MONITOR_DEFAULTTONULL);
            else {
                std::pair<std::wstring, HMONITOR> selection{identity.substr(8), nullptr};
                EnumDisplayMonitors(nullptr, nullptr, findDisplay, reinterpret_cast<LPARAM>(&selection));
                monitor = selection.second;
            }
            if (!monitor) throw hresult_error(E_INVALIDARG, L"The selected monitor is unavailable; refresh the screen list");
            MONITORINFO monitorInfo{}; monitorInfo.cbSize = sizeof(monitorInfo);
            if (!GetMonitorInfoW(monitor, &monitorInfo)) throw hresult_error(HRESULT_FROM_WIN32(GetLastError()));
            captureBounds = monitorInfo.rcMonitor;
            if (gdiCapture) {
                sourceWidth = static_cast<uint32_t>(captureBounds.right - captureBounds.left);
                sourceHeight = static_cast<uint32_t>(captureBounds.bottom - captureBounds.top);
            } else check_hresult(factory->CreateForMonitor(monitor, guid_of<GraphicsCaptureItem>(), put_abi(item)));
        } else {
            HWND window = reinterpret_cast<HWND>(std::stoull(to_string(target.GetString())));
            if (!IsWindow(window) || IsIconic(window)) throw hresult_error(E_INVALIDARG, L"The requested window is missing or minimized");
            cursorWindow = window;
            check_hresult(factory->CreateForWindow(window, guid_of<GraphicsCaptureItem>(), put_abi(item)));
        }
        if (item) { auto size = item.Size(); sourceWidth = size.Width; sourceHeight = size.Height; }
        width = std::min(sourceWidth, number(config, L"maxWidth")) & ~1u;
        height = std::max(2u, static_cast<uint32_t>(static_cast<uint64_t>(sourceHeight) * width / sourceWidth) & ~1u);
        D3D11_VIDEO_PROCESSOR_CONTENT_DESC conversion{};
        conversion.InputFrameFormat = D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE;
        conversion.InputWidth = sourceWidth; conversion.InputHeight = sourceHeight;
        conversion.OutputWidth = width; conversion.OutputHeight = height;
        conversion.InputFrameRate = {fps.load(), 1};
        conversion.OutputFrameRate = {fps.load(), 1};
        conversion.Usage = D3D11_VIDEO_USAGE_PLAYBACK_NORMAL;
        check_hresult(videoDevice->CreateVideoProcessorEnumerator(&conversion, processorEnum.put()));
        check_hresult(videoDevice->CreateVideoProcessor(processorEnum.get(), 0, processor.put()));
        D3D11_VIDEO_PROCESSOR_COLOR_SPACE rgb{}, yuv{};
        rgb.YCbCr_Matrix = 1; rgb.Nominal_Range = 2;
        yuv.YCbCr_Matrix = 1; yuv.Nominal_Range = 1;
        videoContext->VideoProcessorSetStreamColorSpace(processor.get(), 0, &rgb);
        videoContext->VideoProcessorSetOutputColorSpace(processor.get(), &yuv);
        RECT source{0, 0, static_cast<LONG>(sourceWidth), static_cast<LONG>(sourceHeight)};
        RECT destinationRect{0, 0, static_cast<LONG>(width), static_cast<LONG>(height)};
        videoContext->VideoProcessorSetStreamSourceRect(processor.get(), 0, TRUE, &source);
        videoContext->VideoProcessorSetStreamDestRect(processor.get(), 0, TRUE, &destinationRect);
        videoContext->VideoProcessorSetOutputTargetRect(processor.get(), TRUE, &destinationRect);

        createEncoder(bitrate.load());
        frameReady = std::make_shared<winrt::handle>(CreateEventW(nullptr, FALSE, FALSE, nullptr));
        if (!*frameReady) throw hresult_error(HRESULT_FROM_WIN32(GetLastError()));
        if (gdiCapture) {
            createGdiTexture();
        } else {
            com_ptr<IInspectable> directDevice;
            check_hresult(CreateDirect3D11DeviceFromDXGIDevice(device.as<IDXGIDevice>().get(), directDevice.put()));
            pool = Direct3D11CaptureFramePool::CreateFreeThreaded(directDevice.as<IDirect3DDevice>(), DirectXPixelFormat::B8G8R8A8UIntNormalized, 3, item.Size());
            // Capture callbacks only wake the owner; they neither acquire frames nor hold application locks.
            frameReadyToken = pool.FrameArrived([signal = frameReady](auto const&, auto const&) { SetEvent(signal->get()); });
            capture = pool.CreateCaptureSession(item);
            auto closed = [owner = weak_from_this()](auto const&, auto const&) {
                if (auto video = owner.lock()) {
                    std::lock_guard lock(video->outputMutex);
                    video->failure = "The captured window or monitor has closed; refresh the device surface";
                    video->outputReady.notify_all();
                }
            };
            closedToken = item.Closed(closed);
            capture.IsCursorCaptureEnabled(false); capture.StartCapture();
        }
        pacingTimer = CreateWaitableTimerExW(nullptr, nullptr, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS);
        if (!pacingTimer) throw hresult_error(HRESULT_FROM_WIN32(GetLastError()));
        lastReadMs = std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now().time_since_epoch()).count();
        worker = std::jthread([this](std::stop_token stop) { run(stop); });
        JsonObject reply; reply.Insert(L"sessionId", JsonValue::CreateStringValue(sessionId));
        reply.Insert(L"cursorMode", JsonValue::CreateStringValue(L"separate"));
        reply.Insert(L"codec", JsonValue::CreateStringValue(L"h264")); reply.Insert(L"encoder", JsonValue::CreateStringValue(encoderName));
        reply.Insert(L"width", JsonValue::CreateNumberValue(width)); reply.Insert(L"height", JsonValue::CreateNumberValue(height));
        reply.Insert(L"sourceWidth", JsonValue::CreateNumberValue(sourceWidth)); reply.Insert(L"sourceHeight", JsonValue::CreateNumberValue(sourceHeight));
        return reply;
    }

    /// Validates the owner identity before starting unsolicited output.
    bool matchesSession(hstring const& id) const { return id == sessionId; }

    /// Applies encoder controls independently of the continuous output writer.
    void update(JsonObject const& parameters) {
        if (parameters.GetNamedString(L"session_id") != sessionId) throw hresult_invalid_argument(L"Unknown video session");
        lastReadMs = std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now().time_since_epoch()).count();
        auto feedback = parameters.GetNamedObject(L"feedback");
        bitrate = number(feedback, L"bitrateKbps"); fps = number(feedback, L"fps");
        paused = feedback.GetNamedBoolean(L"paused");
        if (feedback.GetNamedBoolean(L"requestKeyFrame")) forceKey = true;
        if (feedback.GetNamedBoolean(L"discardPending")) {
            std::lock_guard lock(outputMutex); output.clear(); queuedBytes = 0; awaitingKey = true; forceKey = true; ++epoch;
        }
    }

    /// Sleeps on encoder output and moves complete access units into the binary writer.
    VideoBatch next(std::stop_token stop) {
        std::unique_lock lock(outputMutex);
        for (;;) {
            outputReady.wait(lock, [this, stop] { return stop.stop_requested() || !output.empty() || pendingCursor.has_value() || !failure.empty(); });
            if (stop.stop_requested() || !failure.empty() || pendingCursor) break;
            if (std::chrono::steady_clock::now() - output.front().queuedAt <= 200ms) break;
            output.clear(); queuedBytes = 0; awaitingKey = true; forceKey = true; ++epoch;
        }
        if (!failure.empty()) throw hresult_error(E_FAIL, to_hstring(failure));
        VideoBatch batch{{}, sourceWidth, sourceHeight, epoch, std::nullopt};
        if (pendingCursor) { batch.cursor = std::move(pendingCursor); pendingCursor.reset(); return batch; }
        if (!output.empty()) {
            queuedBytes -= output.front().data.size();
            batch.packets.push_back(std::move(output.front())); output.pop_front();
        }
        return batch;
    }

    /// Wakes the writer before its thread is joined on owner-pipe shutdown.
    void wakeOutput() { outputReady.notify_all(); }

    /// Stops asynchronous work before destroying graphics and codec resources.
    ~DeviceVideo() {
        if (worker.joinable()) { worker.request_stop(); worker.join(); }
        closeResources();
        if (pacingTimer) CloseHandle(pacingTimer);
    }
};

/// Serves only the owning Host's pipe; no network protocol or forwarding is introduced.
int main() {
    // CRT text mode would corrupt arbitrary H.264 bytes containing line feeds.
    if (_setmode(_fileno(stdout), _O_BINARY) == -1) return ERROR_INVALID_HANDLE;
    init_apartment(apartment_type::multi_threaded);
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    check_hresult(MFStartup(MF_VERSION));
    std::shared_ptr<DeviceVideo> video;
    std::jthread outputWriter;
    std::string line;
    while (std::getline(std::cin, line)) {
        JsonObject reply;
        try {
            auto request = JsonObject::Parse(to_hstring(line)); auto operation = request.GetNamedString(L"operation");
            auto parameters = request.GetNamedObject(L"parameters");
            if (operation == L"video_worker") continue;
            if (operation == L"open_surface_video") { if (video) throw hresult_illegal_method_call(L"Video is already open"); video = std::make_shared<DeviceVideo>(); reply.Insert(L"result", video->open(parameters)); }
            else if (operation == L"start_surface_video") {
                if (!video || outputWriter.joinable() || !video->matchesSession(parameters.GetNamedString(L"session_id")))
                    throw hresult_illegal_method_call(L"Invalid video subscription");
                outputWriter = std::jthread([owner = video](std::stop_token stop) {
                    try {
                        while (!stop.stop_requested()) {
                            auto batch = owner->next(stop);
                            if (stop.stop_requested()) break;
                            writeBatch(batch);
                            if (!std::cout) break;
                        }
                    } catch (hresult_error const& error) {
                        JsonObject failed; failed.Insert(L"error", JsonValue::CreateStringValue(error.message())); writeControl(failed);
                    } catch (std::exception const& error) {
                        JsonObject failed; failed.Insert(L"error", JsonValue::CreateStringValue(to_hstring(error.what()))); writeControl(failed);
                    }
                });
                continue;
            }
            else if (operation == L"update_surface_video") {
                if (!video) throw hresult_illegal_method_call(L"Video is closed");
                video->update(parameters); continue;
            }
            else throw hresult_invalid_argument(L"Unknown native video operation");
        } catch (hresult_error const& error) { std::cerr << "video HRESULT: " << std::hex << static_cast<uint32_t>(error.code()) << std::dec << std::endl; reply.Insert(L"error", JsonValue::CreateStringValue(error.message())); }
        catch (std::exception const& error) { reply.Insert(L"error", JsonValue::CreateStringValue(to_hstring(error.what()))); }
        writeControl(reply);
        if (!std::cout || reply.HasKey(L"error")) break;
    }
    if (outputWriter.joinable()) { outputWriter.request_stop(); video->wakeOutput(); outputWriter.join(); }
    video.reset(); MFShutdown(); return 0;
}
