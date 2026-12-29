/*
 * Copyright (c) 2023-2026 WangBin <wbsecg1 at gmail.com>
 * AI participated
 */
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.
#include "fvp_plugin.h"
#include "../lib/src/callbacks.h"
#include "live_decoder_mf.h"
#include "video_frame_queue.h"
#include <array>
#include <chrono>
#include <flutter/standard_method_codec.h>

#pragma comment(lib, "dxgi.lib")
#pragma comment(lib, "d3d11.lib")

using namespace std;

#define MS_ENSURE(f, ...) MS_CHECK(f, return __VA_ARGS__;)
#define MS_WARN(f) MS_CHECK(f)
#define MS_CHECK(f, ...)  do { \
        HRESULT __ms_hr__ = (f); \
        if (FAILED(__ms_hr__)) { \
            std::clog << #f "  ERROR@" << __LINE__ << __FUNCTION__ << ": (" << std::hex << __ms_hr__ << std::dec << ") " << std::error_code(__ms_hr__, std::system_category()).message() << std::endl << std::flush; \
            __VA_ARGS__ \
        } \
    } while (false)


namespace fvp {

/// Measures local decoded-picture age independently of the remote capture clock.
static int64_t videoTimeUs() {
    return std::chrono::duration_cast<std::chrono::microseconds>(
        std::chrono::steady_clock::now().time_since_epoch()).count();
}

class TexturePlayer final: public Player
{
public:
    TexturePlayer(int64_t handle, const ComPtr<ID3D11Texture2D>& d3d11tex, flutter::TextureRegistrar* texRegistrar)
        : Player(reinterpret_cast<mdkPlayerAPI*>(handle))
        , rt(d3d11tex)
    {
        directVideo = fvp::live::exists(handle);
        ComPtr<ID3D11Device> dev;
        rt->GetDevice(&dev);
        dev->GetImmediateContext(&ctx);

        D3D11_TEXTURE2D_DESC desc;
        rt->GetDesc(&desc);
        desc.MiscFlags |= D3D11_RESOURCE_MISC_SHARED;
        MS_ENSURE(dev->CreateTexture2D(&desc, nullptr, &tex));
        if (directVideo) {
            // Private conversion surfaces never cross into Flutter's graphics device.
            desc.MiscFlags = 0;
            converted[0] = rt;
            for (unsigned index = 1; index < converted.size(); ++index)
                MS_ENSURE(dev->CreateTexture2D(&desc, nullptr, &converted[index]));
            MS_ENSURE(dev.As(&videoDevice));
            MS_ENSURE(ctx.As(&videoContext));
        }

        ComPtr<IDXGIResource> res;
        MS_ENSURE(tex.As(&res));
        HANDLE shared_handle = nullptr;
        MS_ENSURE(res->GetSharedHandle(&shared_handle));
        flt_surface_desc->struct_size = sizeof(FlutterDesktopGpuSurfaceDescriptor);
        flt_surface_desc->handle = shared_handle;// tex.Get();
        //flt_surface_desc->handle = tex.Get(); // eglbind error
        flt_surface_desc->width = flt_surface_desc->visible_width = desc.Width;
        flt_surface_desc->height = flt_surface_desc->visible_height = desc.Height;
        flt_surface_desc->release_context = nullptr;
        flt_surface_desc->release_callback = [](void* release_context) {};
        //flt_surface_desc->format = kFlutterDesktopPixelFormatBGRA8888;
        flt_tex = make_unique<flutter::TextureVariant>(flutter::GpuSurfaceTexture(
            kFlutterDesktopGpuSurfaceTypeDxgiSharedHandle
            //kFlutterDesktopGpuSurfaceTypeD3d11Texture2D
            , [pflt_surface_desc = flt_surface_desc.get(), this, texRegistrar](size_t width, size_t height) {
                if (directVideo) {
                    if (frames.peek(videoTimeUs())) {
                        // Both threads use this device's protected immediate command stream.
                        // Queue the read before this slot can be returned to the producer.
                        ctx->CopyResource(tex.Get(), converted[frames.readable()].Get());
                        ctx->Flush();
                        frames.consume();
                        if (frames.peek(videoTimeUs())) texRegistrar->MarkTextureFrameAvailable(textureId);
                    }
                } else {
                    scoped_lock lock(mtx);
                    ctx->CopyResource(tex.Get(), rt.Get());
                    ctx->Flush();
                }
                return static_cast<const FlutterDesktopGpuSurfaceDescriptor*>(pflt_surface_desc);
            }));
        textureId = texRegistrar->RegisterTexture(flt_tex.get());


        if (directVideo) return;
        D3D11RenderAPI ra{};
        ra.rtv = rt.Get();
        setRenderAPI(&ra);
        setVideoSurfaceSize(desc.Width, desc.Height);
        setRenderCallback([this, texRegistrar](void*) {
            scoped_lock lock(mtx);
            renderVideo();
            texRegistrar->MarkTextureFrameAvailable(textureId);
            });

    }

    ~TexturePlayer() override {
        setRenderCallback(nullptr);
        setVideoSurfaceSize(-1, -1);
    }

    int64_t textureId;

    /// Preserves a two-picture pacing budget without blocking the decoder on raster work.
    fvp::live::FrameSubmission present(IMFSample* sample, flutter::TextureRegistrar* registrar) {
        if (!frames.canWrite()) return fvp::live::FrameSubmission::Coalesced;
        if (!convertSample(sample, frames.writable())) return fvp::live::FrameSubmission::Failed;
        frames.publish(videoTimeUs());
        registrar->MarkTextureFrameAvailable(textureId);
        return fvp::live::FrameSubmission::Queued;
    }

    /// Keeps processor setup and NV12 conversion off Flutter's raster thread.
    bool convertSample(IMFSample* sample, unsigned slot) {
        ComPtr<IMFMediaBuffer> buffer;
        ComPtr<IMFDXGIBuffer> dxgi;
        ComPtr<ID3D11Texture2D> source;
        UINT slice = 0;
        if (FAILED(sample->GetBufferByIndex(0, &buffer)) || FAILED(buffer.As(&dxgi)) ||
            FAILED(dxgi->GetResource(IID_PPV_ARGS(&source))) || FAILED(dxgi->GetSubresourceIndex(&slice))) return false;
        D3D11_TEXTURE2D_DESC input{}, target{};
        source->GetDesc(&input);
        rt->GetDesc(&target);
        if (!processor || input.Width != inputWidth || input.Height != inputHeight) {
            processor.Reset();
            enumerator.Reset();
            for (auto& view : outputViews) view.Reset();
            D3D11_VIDEO_PROCESSOR_CONTENT_DESC content{};
            content.InputFrameFormat = D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE;
            content.InputWidth = input.Width;
            content.InputHeight = input.Height;
            content.OutputWidth = target.Width;
            content.OutputHeight = target.Height;
            content.InputFrameRate = content.OutputFrameRate = {120, 1};
            content.Usage = D3D11_VIDEO_USAGE_PLAYBACK_NORMAL;
            if (FAILED(videoDevice->CreateVideoProcessorEnumerator(&content, &enumerator)) ||
                FAILED(videoDevice->CreateVideoProcessor(enumerator.Get(), 0, &processor))) return false;
            D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC view{};
            view.ViewDimension = D3D11_VPOV_DIMENSION_TEXTURE2D;
            for (unsigned index = 0; index < converted.size(); ++index) {
                if (FAILED(videoDevice->CreateVideoProcessorOutputView(converted[index].Get(), enumerator.Get(),
                                                                      &view, &outputViews[index]))) return false;
            }
            inputWidth = input.Width;
            inputHeight = input.Height;
            videoContext->VideoProcessorSetStreamAutoProcessingMode(processor.Get(), 0, FALSE);
            D3D11_VIDEO_PROCESSOR_COLOR_SPACE color{};
            color.YCbCr_Matrix = 1; // BT.709, matching the desktop encoder.
            color.Nominal_Range = 1;
            videoContext->VideoProcessorSetStreamColorSpace(processor.Get(), 0, &color);
            color.RGB_Range = 0;
            color.Nominal_Range = 2;
            videoContext->VideoProcessorSetOutputColorSpace(processor.Get(), &color);
            RECT destination{0, 0, LONG(target.Width), LONG(target.Height)};
            videoContext->VideoProcessorSetOutputTargetRect(processor.Get(), TRUE, &destination);
            videoContext->VideoProcessorSetStreamDestRect(processor.Get(), 0, TRUE, &destination);
            // The negotiated dimensions exclude decoder surface alignment padding.
            videoContext->VideoProcessorSetStreamSourceRect(processor.Get(), 0, TRUE, &destination);
        }
        ComPtr<ID3D11VideoProcessorInputView> inputView;
        D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC view{};
        view.ViewDimension = D3D11_VPIV_DIMENSION_TEXTURE2D;
        view.Texture2D.ArraySlice = slice;
        if (FAILED(videoDevice->CreateVideoProcessorInputView(source.Get(), enumerator.Get(), &view, &inputView))) return false;
        D3D11_VIDEO_PROCESSOR_STREAM stream{};
        stream.Enable = TRUE;
        stream.pInputSurface = inputView.Get();
        if (FAILED(videoContext->VideoProcessorBlt(processor.Get(), outputViews[slot].Get(), 0, 1, &stream))) return false;
        return true;
    }

private:
    unique_ptr<flutter::TextureVariant> flt_tex;
    unique_ptr<FlutterDesktopGpuSurfaceDescriptor> flt_surface_desc = make_unique<FlutterDesktopGpuSurfaceDescriptor>();
    ComPtr<ID3D11Texture2D> tex;
    ComPtr<ID3D11Texture2D> rt;
    ComPtr<ID3D11DeviceContext> ctx;
    std::array<ComPtr<ID3D11Texture2D>, 3> converted;
    VideoFrameQueue frames;
    mutex mtx;
    ComPtr<ID3D11VideoDevice> videoDevice;
    ComPtr<ID3D11VideoContext> videoContext;
    ComPtr<ID3D11VideoProcessorEnumerator> enumerator;
    ComPtr<ID3D11VideoProcessor> processor;
    std::array<ComPtr<ID3D11VideoProcessorOutputView>, 3> outputViews;
    UINT inputWidth = 0, inputHeight = 0;
    bool directVideo = false;
};

template<typename T>
auto View_GetGraphicsAdapter(T* v) -> decltype(v->GetGraphicsAdapter())
{
    return v ? v->GetGraphicsAdapter() : nullptr;
}

template<typename T>
IDXGIAdapter* View_GetGraphicsAdapter(T v) {
    return nullptr;
}

// Asking the registrar works without an implicit view (headless engine, multi-window apps).
template<typename T>
auto Registrar_GetGraphicsAdapter(T* r, int) -> decltype((void)r->GetGraphicsAdapter((IDXGIAdapter**)nullptr), ComPtr<IDXGIAdapter>())
{
    ComPtr<IDXGIAdapter> adapter;
    r->GetGraphicsAdapter(&adapter);
    return adapter;
}

template<typename T>
ComPtr<IDXGIAdapter> Registrar_GetGraphicsAdapter(T* r, long)
{
    ComPtr<IDXGIAdapter> adapter;
// Flutter transfers ownership of the returned reference to the caller.
    adapter.Attach(View_GetGraphicsAdapter(r->GetView()));
    return adapter;
}

// static
void FvpPlugin::RegisterWithRegistrar(
    flutter::PluginRegistrarWindows *registrar) {
  ComPtr<IDXGIAdapter> adapter = Registrar_GetGraphicsAdapter(registrar, 0);
  if (!adapter)
    clog << "Flutter graphics adapter is not available, texture may be invisible" << endl;
  auto channel =
      std::make_unique<flutter::MethodChannel<flutter::EncodableValue>>(
          registrar->messenger(), "fvp",
          &flutter::StandardMethodCodec::GetInstance());
  auto plugin = std::make_unique<FvpPlugin>(registrar->texture_registrar(), adapter.Get());

  channel->SetMethodCallHandler(
      [plugin_pointer = plugin.get()](const auto &call, auto result) {
        plugin_pointer->HandleMethodCall(call, std::move(result));
      });

  registrar->AddPlugin(std::move(plugin));
}

FvpPlugin::FvpPlugin(flutter::TextureRegistrar* tr, IDXGIAdapter* adapter)
    : texture_registrar_(tr)
    , adapter_(adapter)
{
  MdkCallbacksStartup();
}

FvpPlugin::~FvpPlugin() {
  for (const auto& item : live_players_) fvp::live::detach(item.second);
  MdkCallbacksShutdown();
}

void FvpPlugin::HandleMethodCall(
    const flutter::MethodCall<flutter::EncodableValue> &method_call,
    std::unique_ptr<flutter::MethodResult<flutter::EncodableValue>> result) {
  if (method_call.method_name() == "CreateRT") {
      auto args = std::get<flutter::EncodableMap>(*method_call.arguments());
      const auto width = (UINT)args[flutter::EncodableValue("width")].LongValue();
      const auto height = (UINT)args[flutter::EncodableValue("height")].LongValue();

      const auto handle = args[flutter::EncodableValue("player")].LongValue();
      const bool directVideo = fvp::live::exists(handle);
      // Only the live Media Foundation decoder needs D3D11 video interfaces.
      // MDK draws decoded files into a BGRA render target, including on WARP.
      const UINT flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT |
                         (directVideo ? D3D11_CREATE_DEVICE_VIDEO_SUPPORT : 0u);
      MS_WARN(D3D11CreateDevice(adapter_.Get(),
          adapter_ ? D3D_DRIVER_TYPE_UNKNOWN : D3D_DRIVER_TYPE_HARDWARE,
          nullptr, flags, nullptr, 0, D3D11_SDK_VERSION, &dev_, nullptr, &ctx_));
      if (!dev_) {
          result->Error("device", directVideo ? "Cannot create a Direct3D video decoder device"
                                              : "Cannot create a Direct3D playback surface");
          return;
      }
      ComPtr<ID3D10Multithread> mt;
      if (SUCCEEDED(ctx_.As(&mt)))
          mt->SetMultithreadProtected(TRUE);
      D3D11_TEXTURE2D_DESC desc{
        .Width = width,
        .Height = height,
        .MipLevels = 1,
        .ArraySize = 1,
        .Format = DXGI_FORMAT_B8G8R8A8_UNORM, // rgba eglbind error
        .SampleDesc = {
            .Count = 1,
        },
        .Usage = D3D11_USAGE_DEFAULT,
        .BindFlags = D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE,
        .MiscFlags = D3D11_RESOURCE_MISC_SHARED,// | D3D11_RESOURCE_MISC_SHARED_NTHANDLE
      };

      ComPtr<ID3D11Texture2D> tex;
      MS_WARN(dev_->CreateTexture2D(&desc, nullptr, &tex));
      if (!tex) {
          result->Success();
          return;
      }

      auto player = make_shared<TexturePlayer>(handle, tex, texture_registrar_);
      if (directVideo) {
          const auto weak = weak_ptr<TexturePlayer>(player);
          auto decoder = make_unique<fvp::live::MfDecoder>(handle, dev_.Get(), width, height,
              [weak, registrar = texture_registrar_](IMFSample* sample) {
                  const auto player = weak.lock();
                  return player ? player->present(sample, registrar) : fvp::live::FrameSubmission::Failed;
              });
          if (!fvp::live::attach(handle, std::move(decoder))) {
              texture_registrar_->UnregisterTexture(player->textureId, [player] {});
              result->Error("decoder", "Could not attach the direct hardware decoder");
              return;
          }
          live_players_[player->textureId] = handle;
      }
      result->Success(flutter::EncodableValue(player->textureId));
      players_[player->textureId] = player;
  } else if (method_call.method_name() == "ReleaseRT") {
    auto args = std::get<flutter::EncodableMap>(*method_call.arguments());
    const auto texId = args[flutter::EncodableValue("texture")].LongValue();
    if (auto it = live_players_.find(texId); it != live_players_.end()) {
        fvp::live::detach(it->second);
        live_players_.erase(it);
    }
    // Dart waits for this result before deleting the underlying MDK player.
    // Keep the wrapper alive until Flutter no longer uses its texture callback.
    auto release_result =
        std::shared_ptr<flutter::MethodResult<flutter::EncodableValue>>(
            std::move(result));
    if (auto it = players_.find(texId); it != players_.cend()) {
        auto player = std::move(it->second);
        players_.erase(it);
        player->setRenderCallback(nullptr);
        texture_registrar_->UnregisterTexture(
            texId, [player = std::move(player), release_result]() mutable {
                player.reset();
                release_result->Success();
            });
    } else {
        texture_registrar_->UnregisterTexture(texId, [release_result]() {
            release_result->Success();
        });
    }
  } else if (method_call.method_name() == "MixWithOthers") {
    result->Success();
  } else {
    result->NotImplemented();
  }
}

}  // namespace fvp
