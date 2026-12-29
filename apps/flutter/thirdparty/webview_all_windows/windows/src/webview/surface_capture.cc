#include "webview/surface_capture.h"

#include <memorybuffer.h>
#include <windows.graphics.directx.direct3d11.interop.h>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.Storage.Streams.h>

#include <algorithm>
#include <cmath>
#include <cstring>
#include <utility>

#include "util/d3dutil.h"

namespace webview_all_windows {
using namespace winrt;
using namespace winrt::Windows::Graphics::Capture;
using namespace winrt::Windows::Graphics::Imaging;
using namespace winrt::Windows::Storage::Streams;
using winrt::Windows::System::DispatcherQueue;
using winrt::Windows::Graphics::DirectX::DirectXPixelFormat;

/// Captures an isolated composition subtree without sampling the Flutter window.
void SurfaceCapture::Start(ICoreWebView2CompositionController* controller,
                           int width, int height, Output output) {
  output_ = std::move(output);
  check_hresult(util::CreateD3DDevice(D3D_DRIVER_TYPE_HARDWARE, device_));
  device_->GetImmediateContext(context_.put());
  check_hresult(CreateDirect3D11DeviceFromDXGIDevice(
      device_.as<IDXGIDevice>().get(), reinterpret_cast<IInspectable**>(put_abi(capture_device_))));
  com_ptr<IUnknown> root;
  check_hresult(controller->get_RootVisualTarget(root.put()));
  local_ = root.as<IDCompositionVisual>();
  visual_ = compositor_.CreateContainerVisual();
  Resize(width, height);
  // Keep WebView2's redirected child separate from the capture root.
  const auto browser = compositor_.CreateContainerVisual();
  browser.RelativeSizeAdjustment({1.0f, 1.0f});
  visual_.Children().InsertAtTop(browser);
  controller_.copy_from(controller);
  check_hresult(controller_->put_RootVisualTarget(nullptr));
  check_hresult(controller_->put_RootVisualTarget(browser.as<IUnknown>().get()));
  const auto item = GraphicsCaptureItem::CreateFromVisual(visual_);
  pool_ = Direct3D11CaptureFramePool::Create(capture_device_,
      DirectXPixelFormat::B8G8R8A8UIntNormalized, 3, size_);
  session_ = pool_.CreateCaptureSession(item);
  session_.IsCursorCaptureEnabled(false);
  token_ = pool_.FrameArrived([weak = weak_from_this()](auto const&, auto const&) {
    if (auto self = weak.lock()) {
      try {
        self->OnFrame();
      } catch (const hresult_error& error) {
        self->output_(error.code(), {}, 0, 0);
      }
    }
  });
  session_.StartCapture();
}

/// Detaches all callbacks before restoring the engine-owned visual.
SurfaceCapture::~SurfaceCapture() {
  if (pool_ && token_) pool_.FrameArrived(token_);
  latest_ = nullptr;
  if (session_) session_.Close();
  if (pool_) pool_.Close();
  if (local_) local_->SetContent(nullptr);
  if (controller_) {
    controller_->put_RootVisualTarget(nullptr);
    controller_->put_RootVisualTarget(local_.get());
  }
}

/// Gives the local Flutter visual a GPU mirror while WebView2 owns the capture visual.
void SurfaceCapture::Resize(int width, int height) {
  if (width <= 0 || height <= 0) throw hresult_invalid_argument();
  if (size_.Width == width && size_.Height == height) return;
  com_ptr<IDXGIAdapter> adapter;
  check_hresult(device_.as<IDXGIDevice>()->GetAdapter(adapter.put()));
  com_ptr<IDXGIFactory2> factory;
  check_hresult(adapter->GetParent(IID_PPV_ARGS(factory.put())));
  DXGI_SWAP_CHAIN_DESC1 desc{};
  desc.Width = width;
  desc.Height = height;
  desc.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
  desc.SampleDesc.Count = 1;
  desc.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
  desc.BufferCount = 2;
  desc.SwapEffect = DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL;
  desc.AlphaMode = DXGI_ALPHA_MODE_PREMULTIPLIED;
  check_hresult(factory->CreateSwapChainForComposition(device_.get(), &desc, nullptr, mirror_.put()));
  check_hresult(mirror_->GetBuffer(0, IID_PPV_ARGS(buffer_.put())));
  check_hresult(local_->SetContent(mirror_.get()));
  latest_ = nullptr;
  previous_ = nullptr;
  pending_ = false;
  size_ = {width, height};
  visual_.Size({static_cast<float>(width), static_cast<float>(height)});
  if (pool_) {
    pool_.Recreate(capture_device_, DirectXPixelFormat::B8G8R8A8UIntNormalized, 3, size_);
  }
}

/// Updates the encoder without restarting capture or resizing the webpage.
void SurfaceCapture::SetMotion(bool motion) {
  if (motion_ == motion) return;
  motion_ = motion;
  if (!motion && latest_) {
    previous_ = nullptr;
    pending_ = true;
    Pump();
  }
}

/// Presents the browser directly on the GPU, independently of remote encode speed.
void SurfaceCapture::OnFrame() {
  auto frame = pool_.TryGetNextFrame();
  if (!frame) return;
  while (auto newer = pool_.TryGetNextFrame()) frame = std::move(newer);
  if (frame.ContentSize() != size_) return;
  auto access = frame.Surface().as<::Windows::Graphics::DirectX::Direct3D11::IDirect3DDxgiInterfaceAccess>();
  com_ptr<ID3D11Texture2D> texture;
  check_hresult(access->GetInterface(IID_PPV_ARGS(texture.put())));
  context_->CopyResource(buffer_.get(), texture.get());
  const auto status = mirror_->Present(0, DXGI_PRESENT_DO_NOT_WAIT);
  if (status != DXGI_ERROR_WAS_STILL_DRAWING) check_hresult(status);
  latest_ = std::move(frame);
  pending_ = true;
  Pump();
}

/// Keeps one active conversion and at most the latest pending texture.
void SurfaceCapture::Pump() {
  if (encoding_ || !pending_) return;
  pending_ = false;
  encoding_ = true;
  Encode(weak_from_this(), DispatcherQueue::GetForCurrentThread(), latest_,
         std::move(previous_), motion_);
}

/// Skips the empty visual before WebView2 paints and identical compositor presents.
static bool Unchanged(const SoftwareBitmap& current, const SoftwareBitmap& previous) {
  using ::Windows::Foundation::IMemoryBufferByteAccess;
  const auto pixels = current.LockBuffer(BitmapBufferAccessMode::Read);
  const auto view = pixels.CreateReference();
  BYTE* data = nullptr;
  uint32_t length = 0;
  check_hresult(view.as<IMemoryBufferByteAccess>()->GetBuffer(&data, &length));
  if (!previous) {
    return std::all_of(data, data + length, [](BYTE value) { return value == 0; });
  }
  const auto prior = previous.LockBuffer(BitmapBufferAccessMode::Read);
  const auto reference = prior.CreateReference();
  BYTE* old = nullptr;
  uint32_t old_length = 0;
  check_hresult(reference.as<IMemoryBufferByteAccess>()->GetBuffer(&old, &old_length));
  return old_length == length && std::memcmp(old, data, length) == 0;
}

/// Compresses the D3D surface asynchronously and dispatches only binary bytes to Flutter.
fire_and_forget SurfaceCapture::Encode(std::weak_ptr<SurfaceCapture> owner,
    DispatcherQueue queue, Frame frame, Bitmap previous, bool motion) {
  const auto source = frame.ContentSize();
  const auto edge = (std::max)(source.Width, source.Height);
  const auto ratio = (std::min)(1.0, (motion ? 1080.0 : 1920.0) / edge);
  const auto width = (std::max)(1L, std::lround(source.Width * ratio));
  const auto height = (std::max)(1L, std::lround(source.Height * ratio));
  std::vector<uint8_t> jpeg;
  HRESULT result = S_OK;
  Bitmap bitmap{nullptr};
  try {
    co_await resume_background();
    bitmap = co_await SoftwareBitmap::CreateCopyFromSurfaceAsync(
        frame.Surface(), BitmapAlphaMode::Premultiplied);
    frame = nullptr;
    if (!Unchanged(bitmap, previous)) {
      previous = nullptr;
      InMemoryRandomAccessStream stream;
      BitmapPropertySet properties;
      properties.Insert(L"ImageQuality", BitmapTypedValue(box_value(motion ? 0.55f : 0.8f),
          winrt::Windows::Foundation::PropertyType::Single));
      auto encoder = co_await BitmapEncoder::CreateAsync(BitmapEncoder::JpegEncoderId(), stream, properties);
      encoder.SetSoftwareBitmap(bitmap);
      encoder.BitmapTransform().ScaledWidth(width);
      encoder.BitmapTransform().ScaledHeight(height);
      encoder.BitmapTransform().InterpolationMode(BitmapInterpolationMode::Linear);
      co_await encoder.FlushAsync();
      const auto length = stream.Size();
      if (!length || length > 2 * 1024 * 1024) throw hresult_error(E_BOUNDS);
      const auto bytes = static_cast<uint32_t>(length);
      const auto data = co_await stream.GetInputStreamAt(0).ReadAsync(Buffer(bytes), bytes, InputStreamOptions::None);
      if (data.Length() != bytes) throw hresult_error(E_FAIL);
      jpeg.assign(data.data(), data.data() + bytes);
    }
  } catch (...) {
    result = to_hresult();
  }
  if (owner.expired() || !(co_await resume_foreground(queue))) co_return;
  if (auto self = owner.lock()) {
    self->encoding_ = false;
    if (source == self->size_) {
      if (motion == self->motion_) self->previous_ = std::move(bitmap);
      if (FAILED(result) || !jpeg.empty()) {
        self->output_(result, std::move(jpeg), width, height);
      }
    }
    self->Pump();
  }
}

}  // namespace webview_all_windows
