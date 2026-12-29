#pragma once

#include <WebView2.h>
#include <d3d11.h>
#include <dcomp.h>
#include <dxgi1_2.h>
#include <winrt/Windows.Graphics.Capture.h>
#include <winrt/Windows.Graphics.DirectX.Direct3D11.h>
#include <winrt/Windows.Graphics.Imaging.h>
#include <winrt/Windows.System.h>
#include <winrt/Windows.UI.Composition.h>

#include <functional>
#include <memory>
#include <vector>

namespace webview_all_windows {

/// Keeps the capture target confined to the WebView2 visual, including offscreen tabs.
class SurfaceCapture final : public std::enable_shared_from_this<SurfaceCapture> {
 public:
  using Output = std::function<void(HRESULT, std::vector<uint8_t>, int, int)>;

  /// Binds one capture session to the existing controller and local Flutter visual.
  void Start(ICoreWebView2CompositionController* controller, int width, int height,
             Output output);
  /// Restores direct local composition when the last remote viewer leaves.
  ~SurfaceCapture();
  /// Tracks the physical WebView bounds without changing its logical viewport.
  void Resize(int width, int height);
  /// Changes encoder settings in place and refreshes still text at full detail.
  void SetMotion(bool motion);

 private:
  using Bitmap = winrt::Windows::Graphics::Imaging::SoftwareBitmap;
  using Frame = winrt::Windows::Graphics::Capture::Direct3D11CaptureFrame;
  /// Mirrors the newest texture to Flutter and replaces any pending encode.
  void OnFrame();
  /// Runs only one asynchronous JPEG conversion at a time.
  void Pump();
  /// Reads and compresses a retained surface outside the WebView2 STA.
  static winrt::fire_and_forget Encode(std::weak_ptr<SurfaceCapture> owner,
      winrt::Windows::System::DispatcherQueue queue, Frame frame, Bitmap previous, bool motion);

  winrt::com_ptr<ICoreWebView2CompositionController> controller_;
  winrt::com_ptr<IDCompositionVisual> local_;
  winrt::com_ptr<ID3D11Device> device_;
  winrt::com_ptr<ID3D11DeviceContext> context_;
  winrt::com_ptr<IDXGISwapChain1> mirror_;
  winrt::com_ptr<ID3D11Texture2D> buffer_;
  winrt::Windows::UI::Composition::Compositor compositor_;
  winrt::Windows::UI::Composition::ContainerVisual visual_{nullptr};
  winrt::Windows::Graphics::DirectX::Direct3D11::IDirect3DDevice capture_device_{nullptr};
  winrt::Windows::Graphics::Capture::Direct3D11CaptureFramePool pool_{nullptr};
  winrt::Windows::Graphics::Capture::GraphicsCaptureSession session_{nullptr};
  winrt::event_token token_{};
  winrt::Windows::Graphics::SizeInt32 size_{};
  Frame latest_{nullptr};
  Bitmap previous_{nullptr};
  Output output_;
  bool encoding_ = false;
  bool pending_ = false;
  bool motion_ = false;
};

}  // namespace webview_all_windows
