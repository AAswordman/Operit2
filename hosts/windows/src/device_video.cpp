// Native WGC -> D3D11 NV12 -> hardware Media Foundation H.264 access units.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <d3d11.h>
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

using namespace winrt;
using namespace winrt::Windows::Data::Json;
using namespace winrt::Windows::Graphics::Capture;
using namespace winrt::Windows::Graphics::DirectX;
using namespace winrt::Windows::Graphics::DirectX::Direct3D11;
using namespace std::chrono_literals;

/// Reads an explicitly required unsigned JSON field.
static uint32_t number(JsonObject const& object, wchar_t const* name) {
    double value = object.GetNamedNumber(name);
    if (value < 0 || value > UINT32_MAX) throw hresult_invalid_argument(L"Invalid native video option");
    return static_cast<uint32_t>(value);
}

/// Retains one complete H.264 access unit and its encoder timestamp.
struct Packet { std::vector<uint8_t> data; uint64_t pts, sequence; bool key; };

/// Moves encoded allocations out of the capture lock before any pipe I/O.
struct VideoBatch {
    std::deque<Packet> packets;
    uint32_t sourceWidth, sourceHeight;
    uint64_t epoch;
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

/// Owns the native graphics device, capture pool and hardware encoder as one session.
class DeviceVideo : public std::enable_shared_from_this<DeviceVideo> {
    /// Retains one additional native monitor without copying its pixels through CPU memory.
    struct MonitorSource {
        GraphicsCaptureItem item{nullptr};
        Direct3D11CaptureFramePool pool{nullptr};
        GraphicsCaptureSession capture{nullptr};
        Direct3D11CaptureFrame newest{nullptr};
        event_token token{};
        event_token closedToken{};
        RECT bounds{};
        bool initialized = false;
    };
    com_ptr<ID3D11Device> device;
    com_ptr<ID3D11DeviceContext> context;
    com_ptr<ID3D11VideoDevice> videoDevice;
    com_ptr<ID3D11VideoContext> videoContext;
    com_ptr<ID3D11VideoProcessorEnumerator> processorEnum;
    com_ptr<ID3D11VideoProcessor> processor;
    com_ptr<IMFDXGIDeviceManager> manager;
    com_ptr<IMFVideoSampleAllocatorEx> allocator;
    com_ptr<IMFTransform> encoder;
    com_ptr<IMFMediaEventGenerator> events;
    com_ptr<ICodecAPI> codec;
    GraphicsCaptureItem item{nullptr};
    Direct3D11CaptureFramePool pool{nullptr};
    GraphicsCaptureSession capture{nullptr};
    std::vector<std::shared_ptr<MonitorSource>> monitors;
    com_ptr<ID3D11Texture2D> desktopTexture;
    RECT desktopBounds{}, primaryBounds{};
    bool primaryInitialized = false;
    uint32_t primaryWidth = 0, primaryHeight = 0;
    std::mutex frameMutex, outputMutex;
    std::condition_variable outputReady;
    Direct3D11CaptureFrame newest{nullptr};
    std::deque<Packet> output;
    std::jthread worker;
    std::string failure;
    hstring sessionId, encoderName;
    uint32_t sourceWidth = 0, sourceHeight = 0, width = 0, height = 0;
    std::atomic<uint32_t> fps{30}, bitrate{4000};
    std::atomic<bool> forceKey{false};
    std::atomic<bool> stopping{false};
    std::atomic<int64_t> lastReadMs{0};
    event_token frameToken{};
    event_token closedToken{};
    uint64_t sequence = 0, epoch = 1;
    size_t queuedBytes = 0;
    bool awaitingKey = true;

    /// Collects physical monitor identities before creating any graphics capture resources.
    static BOOL CALLBACK enumerateMonitor(HMONITOR monitor, HDC, LPRECT bounds, LPARAM opaque) {
        reinterpret_cast<std::vector<std::pair<HMONITOR, RECT>>*>(opaque)->push_back({monitor, *bounds});
        return TRUE;
    }

    /// Copies only newly captured monitor surfaces into a GPU desktop canvas.
    bool updateDesktop() {
        bool changed = false;
        std::lock_guard lock(frameMutex);
        auto copy = [&](Direct3D11CaptureFrame& frame, RECT bounds, uint32_t expectedWidth, uint32_t expectedHeight, bool& initialized) {
            if (!frame) return;
            auto size = frame.ContentSize();
            if (size.Width != expectedWidth || size.Height != expectedHeight) throw hresult_error(E_CHANGED_STATE, L"Surface geometry changed; reopen the video session");
            auto access = frame.Surface().as<::Windows::Graphics::DirectX::Direct3D11::IDirect3DDxgiInterfaceAccess>();
            com_ptr<ID3D11Texture2D> texture;
            check_hresult(access->GetInterface(__uuidof(ID3D11Texture2D), texture.put_void()));
            D3D11_BOX source{0, 0, 0, expectedWidth, expectedHeight, 1};
            context->CopySubresourceRegion(desktopTexture.get(), 0, bounds.left - desktopBounds.left,
                bounds.top - desktopBounds.top, 0, texture.get(), 0, &source);
            frame.Close(); frame = nullptr; initialized = true; changed = true;
        };
        copy(newest, primaryBounds, primaryWidth, primaryHeight, primaryInitialized);
        bool initialized = primaryInitialized;
        for (auto& monitor : monitors) {
            auto size = monitor->item.Size();
            copy(monitor->newest, monitor->bounds, size.Width, size.Height, monitor->initialized);
            initialized = initialized && monitor->initialized;
        }
        return changed && initialized;
    }

    /// Configures one native codec property without hiding a rejected configuration.
    void property(GUID const& name, uint32_t value) {
        VARIANT variant{}; variant.vt = VT_UI4; variant.ulVal = value;
        check_hresult(codec->SetValue(&name, &variant));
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
        check_hresult(MFCreateVideoSampleAllocatorEx(__uuidof(IMFVideoSampleAllocatorEx), allocator.put_void()));
        check_hresult(allocator->SetDirectXManager(manager.get()));
        com_ptr<IMFAttributes> allocation;
        check_hresult(MFCreateAttributes(allocation.put(), 2));
        check_hresult(allocation->SetUINT32(MF_SA_D3D11_BINDFLAGS, D3D11_BIND_RENDER_TARGET));
        check_hresult(allocator->InitializeSampleAllocatorEx(4, 8, allocation.get(), raw.get()));
        events = encoder.as<IMFMediaEventGenerator>();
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
        D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC out{};
        out.ViewDimension = D3D11_VPOV_DIMENSION_TEXTURE2DARRAY;
        out.Texture2DArray.MipSlice = 0; out.Texture2DArray.FirstArraySlice = subresource; out.Texture2DArray.ArraySize = 1;
        com_ptr<ID3D11VideoProcessorOutputView> outputView;
        check_hresult(videoDevice->CreateVideoProcessorOutputView(destination.get(), processorEnum.get(), &out, outputView.put()));
        RECT source{0, 0, static_cast<LONG>(sourceWidth), static_cast<LONG>(sourceHeight)};
        RECT target{0, 0, static_cast<LONG>(width), static_cast<LONG>(height)};
        videoContext->VideoProcessorSetStreamSourceRect(processor.get(), 0, TRUE, &source);
        videoContext->VideoProcessorSetStreamDestRect(processor.get(), 0, TRUE, &target);
        videoContext->VideoProcessorSetOutputTargetRect(processor.get(), TRUE, &target);
        D3D11_VIDEO_PROCESSOR_STREAM stream{}; stream.Enable = TRUE; stream.pInputSurface = inputView.get();
        check_hresult(videoContext->VideoProcessorBlt(processor.get(), outputView.get(), 0, 1, &stream));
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
        com_ptr<IMFMediaBuffer> buffer;
        check_hresult(sample->ConvertToContiguousBuffer(buffer.put()));
        BYTE* bytes = nullptr; DWORD size = 0;
        check_hresult(buffer->Lock(&bytes, nullptr, &size));
        std::vector<uint8_t> data(bytes, bytes + size);
        check_hresult(buffer->Unlock());
        UINT32 key = 0; sample->GetUINT32(MFSampleExtension_CleanPoint, &key);
        LONGLONG pts = 0; check_hresult(sample->GetSampleTime(&pts));
        std::lock_guard lock(outputMutex);
        if (output.size() >= 60 || queuedBytes + data.size() > 8 * 1024 * 1024) {
            output.clear(); queuedBytes = 0; awaitingKey = true; forceKey = true; ++epoch;
        }
        if (awaitingKey && !key) return;
        if (key) awaitingKey = false;
        queuedBytes += data.size();
        output.push_back({std::move(data), static_cast<uint64_t>(pts / 10), ++sequence, key != 0});
        outputReady.notify_one();
    }

    /// Runs capture pacing and asynchronous hardware transform work outside the UI/input threads.
    void run(std::stop_token stop) {
        init_apartment(apartment_type::multi_threaded);
        auto start = std::chrono::steady_clock::now(), next = start;
        UINT inputCredits = 0; uint32_t currentBitrate = bitrate.load();
        bool expired = false;
        try {
            while (!stop.stop_requested()) {
                auto currentMs = std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now().time_since_epoch()).count();
                if (currentMs - lastReadMs.load() > 15000) throw hresult_error(E_ABORT, L"Video reader lease expired");
                // Drain all transform events before pacing another capture frame.
                for (;;) {
                    com_ptr<IMFMediaEvent> event;
                    HRESULT hr = events->GetEvent(MF_EVENT_FLAG_NO_WAIT, event.put());
                    if (hr == MF_E_NO_EVENTS_AVAILABLE) break;
                    check_hresult(hr);
                    MediaEventType type{}; check_hresult(event->GetType(&type));
                    HRESULT eventStatus{}; check_hresult(event->GetStatus(&eventStatus)); check_hresult(eventStatus);
                    if (type == METransformNeedInput) ++inputCredits;
                    if (type == METransformHaveOutput) drain();
                }
                if (currentBitrate != bitrate.load()) { currentBitrate = bitrate.load(); property(CODECAPI_AVEncCommonMeanBitRate, currentBitrate * 1000); }
                if (forceKey.exchange(false)) property(CODECAPI_AVEncVideoForceKeyFrame, 1);
                auto now = std::chrono::steady_clock::now();
                if (inputCredits && now >= next) {
                    if (desktopTexture) {
                        if (updateDesktop()) {
                            uint64_t pts = std::chrono::duration_cast<std::chrono::microseconds>(now - start).count();
                            auto sample = convert(desktopTexture.get(), pts);
                            check_hresult(encoder->ProcessInput(0, sample.get(), 0));
                            --inputCredits;
                            const auto interval = std::chrono::microseconds(1000000 / fps.load());
                            next += interval;
                            if (next <= now) next = now + interval;
                        }
                        std::this_thread::sleep_for(1ms);
                        continue;
                    }
                    Direct3D11CaptureFrame frame{nullptr};
                    { std::lock_guard lock(frameMutex); frame = newest; newest = nullptr; }
                    if (frame) {
                        auto size = frame.ContentSize();
                        if (size.Width != sourceWidth || size.Height != sourceHeight) throw hresult_error(E_CHANGED_STATE, L"Surface geometry changed; reopen the video session");
                        auto access = frame.Surface().as<::Windows::Graphics::DirectX::Direct3D11::IDirect3DDxgiInterfaceAccess>();
                        com_ptr<ID3D11Texture2D> texture;
                        check_hresult(access->GetInterface(__uuidof(ID3D11Texture2D), texture.put_void()));
                        uint64_t pts = std::chrono::duration_cast<std::chrono::microseconds>(now - start).count();
                        auto sample = convert(texture.get(), pts);
                        check_hresult(encoder->ProcessInput(0, sample.get(), 0));
                        --inputCredits; frame.Close();
                        const auto interval = std::chrono::microseconds(1000000 / fps.load());
                        next += interval;
                        if (next <= now) next = now + interval;
                    }
                }
                std::this_thread::sleep_for(1ms);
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
            if (pool) { pool.FrameArrived(frameToken); pool.Close(); pool = nullptr; }
            for (auto& monitor : monitors) {
                monitor->item.Closed(monitor->closedToken);
                if (monitor->capture) monitor->capture.Close();
                if (monitor->pool) { monitor->pool.FrameArrived(monitor->token); monitor->pool.Close(); }
                if (monitor->newest) monitor->newest.Close();
            }
            monitors.clear(); desktopTexture = nullptr;
            { std::lock_guard lock(frameMutex); if (newest) { newest.Close(); newest = nullptr; } }
        } catch (hresult_error const& error) { std::cerr << "Video capture cleanup: " << to_string(error.message()) << std::endl; }
        if (encoder) encoder->ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
        events = nullptr; codec = nullptr; encoder = nullptr;
        if (allocator) allocator->UninitializeSampleAllocator();
        allocator = nullptr; processor = nullptr; processorEnum = nullptr;
    }

public:
    /// Starts one explicit desktop/window capture with a verified hardware-only encoder.
    JsonObject open(JsonObject const& parameters) {
        auto config = parameters.GetNamedObject(L"config");
        fps = number(config, L"fps"); bitrate = number(config, L"bitrateKbps");
        GUID id{}; check_hresult(CoCreateGuid(&id)); wchar_t identity[40]{}; StringFromGUID2(id, identity, 40); sessionId = identity;
        UINT flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
        check_hresult(D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr, flags, nullptr, 0, D3D11_SDK_VERSION, device.put(), nullptr, context.put()));
        auto multithread = context.as<ID3D10Multithread>(); multithread->SetMultithreadProtected(TRUE);
        videoDevice = device.as<ID3D11VideoDevice>(); videoContext = context.as<ID3D11VideoContext>();
        UINT token = 0; check_hresult(MFCreateDXGIDeviceManager(&token, manager.put())); check_hresult(manager->ResetDevice(device.get(), token));
        auto factory = get_activation_factory<GraphicsCaptureItem, IGraphicsCaptureItemInterop>();
        auto target = parameters.GetNamedValue(L"target_window_id");
        if (target.ValueType() == JsonValueType::Null) {
            std::vector<std::pair<HMONITOR, RECT>> displays;
            if (!EnumDisplayMonitors(nullptr, nullptr, enumerateMonitor, reinterpret_cast<LPARAM>(&displays)) || displays.empty())
                throw hresult_error(E_FAIL, L"No desktop monitor is available");
            primaryBounds = displays[0].second; desktopBounds = primaryBounds;
            check_hresult(factory->CreateForMonitor(displays[0].first, guid_of<GraphicsCaptureItem>(), put_abi(item)));
            for (size_t index = 1; index < displays.size(); ++index) {
                auto source = std::make_shared<MonitorSource>(); source->bounds = displays[index].second;
                check_hresult(factory->CreateForMonitor(displays[index].first, guid_of<GraphicsCaptureItem>(), put_abi(source->item)));
                RECT combined{}; UnionRect(&combined, &desktopBounds, &source->bounds); desktopBounds = combined;
                monitors.push_back(std::move(source));
            }
        } else {
            HWND window = reinterpret_cast<HWND>(std::stoull(to_string(target.GetString())));
            if (!IsWindow(window) || IsIconic(window)) throw hresult_error(E_INVALIDARG, L"The requested window is missing or minimized");
            check_hresult(factory->CreateForWindow(window, guid_of<GraphicsCaptureItem>(), put_abi(item)));
        }
        auto size = item.Size(); sourceWidth = size.Width; sourceHeight = size.Height;
        primaryWidth = sourceWidth; primaryHeight = sourceHeight;
        if (!monitors.empty()) {
            sourceWidth = desktopBounds.right - desktopBounds.left; sourceHeight = desktopBounds.bottom - desktopBounds.top;
            D3D11_TEXTURE2D_DESC canvas{}; canvas.Width = sourceWidth; canvas.Height = sourceHeight;
            canvas.MipLevels = 1; canvas.ArraySize = 1; canvas.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
            canvas.SampleDesc.Count = 1; canvas.Usage = D3D11_USAGE_DEFAULT;
            canvas.BindFlags = D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE;
            check_hresult(device->CreateTexture2D(&canvas, nullptr, desktopTexture.put()));
            com_ptr<ID3D11RenderTargetView> view;
            check_hresult(device->CreateRenderTargetView(desktopTexture.get(), nullptr, view.put()));
            float black[4]{0, 0, 0, 1}; context->ClearRenderTargetView(view.get(), black);
        }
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
        createEncoder(bitrate.load());
        com_ptr<IInspectable> directDevice;
        check_hresult(CreateDirect3D11DeviceFromDXGIDevice(device.as<IDXGIDevice>().get(), directDevice.put()));
        pool = Direct3D11CaptureFramePool::CreateFreeThreaded(directDevice.as<IDirect3DDevice>(), DirectXPixelFormat::B8G8R8A8UIntNormalized, 3, size);
        frameToken = pool.FrameArrived([this, owner = weak_from_this()](auto const& sender, auto const&) {
            auto lifetime = owner.lock(); if (!lifetime) return;
            try {
                if (stopping) return;
                auto frame = sender.TryGetNextFrame();
                std::lock_guard lock(frameMutex);
                if (stopping) { if (frame) frame.Close(); return; }
                if (newest) newest.Close(); newest = frame;
            } catch (hresult_error const& error) {
                if (!stopping) { std::lock_guard lock(outputMutex); failure = to_string(error.message()); outputReady.notify_all(); }
            }
        });
        capture = pool.CreateCaptureSession(item);
        auto closed = [owner = weak_from_this()](auto const&, auto const&) {
            if (auto video = owner.lock()) {
                std::lock_guard lock(video->outputMutex);
                video->failure = "The captured window or monitor has closed; refresh the device surface";
                video->outputReady.notify_all();
            }
        };
        closedToken = item.Closed(closed);
        capture.IsCursorCaptureEnabled(true); capture.StartCapture();
        for (auto& source : monitors) {
            auto monitor = source;
            monitor->pool = Direct3D11CaptureFramePool::CreateFreeThreaded(directDevice.as<IDirect3DDevice>(),
                DirectXPixelFormat::B8G8R8A8UIntNormalized, 3, monitor->item.Size());
            monitor->token = monitor->pool.FrameArrived([this, monitor, owner = weak_from_this()](auto const& sender, auto const&) {
                auto lifetime = owner.lock(); if (!lifetime) return;
                try {
                    if (stopping) return;
                    auto frame = sender.TryGetNextFrame();
                    std::lock_guard lock(frameMutex);
                    if (stopping) { if (frame) frame.Close(); return; }
                    if (monitor->newest) monitor->newest.Close(); monitor->newest = frame;
                } catch (hresult_error const& error) {
                    if (!stopping) { std::lock_guard lock(outputMutex); failure = to_string(error.message()); outputReady.notify_all(); }
                }
            });
            monitor->capture = monitor->pool.CreateCaptureSession(monitor->item);
            monitor->closedToken = monitor->item.Closed(closed);
            monitor->capture.IsCursorCaptureEnabled(true); monitor->capture.StartCapture();
        }
        lastReadMs = std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now().time_since_epoch()).count();
        worker = std::jthread([this](std::stop_token stop) { run(stop); });
        JsonObject reply; reply.Insert(L"sessionId", JsonValue::CreateStringValue(sessionId));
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
        if (feedback.GetNamedBoolean(L"requestKeyFrame")) forceKey = true;
        if (feedback.GetNamedBoolean(L"discardPending")) {
            std::lock_guard lock(outputMutex); output.clear(); queuedBytes = 0; awaitingKey = true; forceKey = true; ++epoch;
        }
    }

    /// Sleeps on encoder output and moves complete access units into the binary writer.
    VideoBatch next(std::stop_token stop) {
        std::unique_lock lock(outputMutex);
        outputReady.wait(lock, [this, stop] { return stop.stop_requested() || !output.empty() || !failure.empty(); });
        if (!failure.empty()) throw hresult_error(E_FAIL, to_hstring(failure));
        VideoBatch batch{{}, sourceWidth, sourceHeight, epoch};
        batch.packets.swap(output); queuedBytes = 0;
        return batch;
    }

    /// Wakes the writer before its thread is joined on owner-pipe shutdown.
    void wakeOutput() { outputReady.notify_all(); }

    /// Stops asynchronous work before destroying graphics and codec resources.
    ~DeviceVideo() {
        if (worker.joinable()) { worker.request_stop(); worker.join(); }
        closeResources();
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
