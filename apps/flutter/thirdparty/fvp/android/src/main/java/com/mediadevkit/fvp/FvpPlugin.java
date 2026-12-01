/*
 * Copyright (c) 2023-2026 WangBin <wbsecg1 at gmail.com>
 */
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.
package com.mediadevkit.fvp;

import android.media.MediaCodecInfo;
import android.media.MediaCodecList;
import android.os.Build;
import android.util.Log;
import android.view.Surface;

import androidx.annotation.NonNull;

import java.util.HashMap;
import java.util.Map;

import io.flutter.embedding.engine.plugins.FlutterPlugin;
import io.flutter.plugin.common.MethodCall;
import io.flutter.plugin.common.MethodChannel;
import io.flutter.plugin.common.MethodChannel.MethodCallHandler;
import io.flutter.plugin.common.MethodChannel.Result;
import io.flutter.view.TextureRegistry;
import io.flutter.view.TextureRegistry.SurfaceProducer;

/** FvpPlugin */
public class FvpPlugin implements FlutterPlugin, MethodCallHandler {
  /// The MethodChannel that will the communication between Flutter and native Android
  ///
  /// This local reference serves to register the plugin with the Flutter Engine and unregister it
  /// when the Flutter Engine is detached from the Activity
  private MethodChannel channel;
  // https://api.flutter.dev/javadoc/io/flutter/view/TextureRegistry.html
  private TextureRegistry texRegistry;
  private Map<Long, TextureSurface> textures;

  /** Serializes native attachments with the Flutter-owned Surface lifetime. */
  interface SurfaceBinding {
    /** Binds native output and reports initialization failure to the owner. */
    boolean attach(long textureId, Surface surface);
    /** Stops native output before Flutter destroys the current Surface. */
    void suspend(long textureId);
    /** Ends native ownership before the texture registration is released. */
    void close(long textureId);
  }

  /** Lets Flutter select the texture implementation for its actual renderer. */
  static final class TextureSurface implements SurfaceProducer.Callback {
    private final SurfaceProducer producer;
    private final SurfaceBinding binding;
    private boolean attached;
    private boolean released;

    /** Registers lifecycle callbacks before obtaining the initial Surface. */
    TextureSurface(SurfaceProducer producer, SurfaceBinding binding, int width, int height) {
      this.producer = producer;
      this.binding = binding;
      producer.setSize(width, height);
      producer.setCallback(this);
    }

    /** Attaches each Surface once, including replacements after background cleanup. */
    boolean attach() {
      if (released) return false;
      if (!attached) attached = binding.attach(producer.id(), producer.getSurface());
      return attached;
    }

    /** Reopens native output only after Flutter supplies a replacement Surface. */
    @Override
    public void onSurfaceAvailable() {
      attach();
    }

    /** Retains the receiver identity while stopping writes to the invalid Surface. */
    @Override
    public void onSurfaceCleanup() {
      if (released || !attached) return;
      attached = false;
      binding.suspend(producer.id());
    }

    /** Removes callbacks and stops native output before releasing Flutter's texture. */
    void close() {
      if (released) return;
      released = true;
      producer.setCallback(null);
      try {
        binding.close(producer.id());
      } finally {
        producer.release();
      }
    }
  }

  /** Registers video output without inferring the engine renderer from manifest defaults. */
  @Override
  public void onAttachedToEngine(@NonNull FlutterPluginBinding flutterPluginBinding) {
    channel = new MethodChannel(flutterPluginBinding.getBinaryMessenger(), "fvp");
    channel.setMethodCallHandler(this);
    texRegistry = flutterPluginBinding.getTextureRegistry();
    textures = new HashMap<>();
    // SurfaceView output for VideoViewType.platformView (full display
    // resolution on TVs with an upscaled UI layer; tunneled playback).
    flutterPluginBinding.getPlatformViewRegistry().registerViewFactory("fvp/video-view", new FvpVideoViewFactory());
  }

  /** Creates and releases native output using Flutter's renderer-independent Surface API. */
  @Override
  public void onMethodCall(@NonNull MethodCall call, @NonNull Result result) {
    if (call.method.equals("CreateRT")) {
      final Number h = call.argument("player");  // directly cast to long: java.lang.Integer cannot be cast to java.lang.Long
      final long handle = h.longValue();
      final int width = (int)call.argument("width");
      final int height = (int)call.argument("height");
      final boolean tunnel = (boolean)call.argument("tunnel");
      final boolean live = nativeIsLive(handle);
      final String component = live ? hardwareDecoder(width, height) : null;
      if (live && component == null) {
        result.error("decoder", "No hardware H.264 decoder supports the negotiated dimensions", null);
        return;
      }
      final SurfaceProducer producer = texRegistry.createSurfaceProducer();
      final long texId = producer.id();
      final TextureSurface texture = new TextureSurface(producer, new SurfaceBinding() {
        /** Binds direct hardware decoding or the regular player's native renderer. */
        @Override
        public boolean attach(long textureId, Surface surface) {
          if (live) {
            return nativeSetLiveSurface(handle, textureId, surface, width, height, component);
          }
          nativeSetSurface(handle, textureId, surface, width, height, tunnel);
          return true;
        }

        /** Suspends the codec before the engine destroys its Surface. */
        @Override
        public void suspend(long textureId) {
          nativeSetSurface(handle, textureId, null, 0, 0, tunnel);
        }

        /** Ends receiver ownership even when its Surface is currently suspended. */
        @Override
        public void close(long textureId) {
          if (live) {
            nativeCloseLive(handle, textureId);
          } else {
            nativeSetSurface(0, textureId, null, -1, -1, tunnel);
          }
        }
      }, width, height);
      if (!texture.attach()) {
        texture.close();
        result.error("decoder", "Could not attach the direct hardware decoder", null);
        return;
      }
      textures.put(texId, texture);
      Log.i("FvpPlugin", "Created SurfaceProducer texture " + texId + " ("
          + producer.getClass().getSimpleName() + "), directVideo=" + live);
      result.success(texId);
    } else if (call.method.equals("ReleaseRT")) {
      final Number textureId = call.argument("texture");
      final long texId = textureId.longValue();
      final TextureSurface texture = textures.remove(texId);
      if (texture == null) {
        Log.w("FvpPlugin", "onMethodCall: ReleaseRT texId not found: " + texId);
      } else {
        texture.close();
      }
      Log.i("FvpPlugin", "onMethodCall: ReleaseRT texId: " + texId + ", textures: " + textures.size());
      result.success(null);
    } else if (call.method.equals("MixWithOthers")) {
      // TODO: Implement actual business.
      result.success(null);
    } else {
      result.notImplemented();
    }
  }

  /** Releases every native producer before the Flutter engine discards its registry. */
  @Override
  public void onDetachedFromEngine(@NonNull FlutterPluginBinding binding) {
    channel.setMethodCallHandler(null);
    Log.i("FvpPlugin", "onDetachedFromEngine: ");
    for (TextureSurface texture : textures.values()) texture.close();
    textures.clear();
  }

  /*!
    \param playerHandle null to destroy
    \param texId a TextureRegistry id, or a negative synthetic id for platform views (FvpVideoView)
   */
  static native void nativeSetSurface(long playerHandle, long texId, Surface surface, int w, int h, boolean tunnel);

  /*!
    Surface size change (SurfaceHolder.Callback.surfaceChanged). Only the GL
    render path needs it; with "tunnel" the decoder owns the buffer geometry.
   */
  static native void nativeSetSurfaceSize(long texId, int w, int h);

  /** Selects a hardware component using platform capability metadata. */
  private static String hardwareDecoder(int width, int height) {
    if (Build.VERSION.SDK_INT < 29) return null;
    for (MediaCodecInfo info : new MediaCodecList(MediaCodecList.ALL_CODECS).getCodecInfos()) {
      if (info.isEncoder() || !info.isHardwareAccelerated()) continue;
      for (String type : info.getSupportedTypes()) {
        if (!type.equalsIgnoreCase("video/avc")) continue;
        MediaCodecInfo.VideoCapabilities caps = info.getCapabilitiesForType(type).getVideoCapabilities();
        if (caps != null && caps.isSizeSupported(width, height)) return info.getName();
      }
    }
    return null;
  }

  /** Identifies a native access-unit receiver before creating its output Surface. */
  static native boolean nativeIsLive(long handle);

  /** Installs direct hardware decoding without a media container or player queue. */
  static native boolean nativeSetLiveSurface(long handle, long texture, Surface surface,
      int width, int height, String component);

  /** Closes a receiver whose output Surface may already have been suspended. */
  static native void nativeCloseLive(long handle, long texture);

  static {
    try {
        System.loadLibrary("mdk");
        System.loadLibrary("fvp");
    } catch (UnsatisfiedLinkError e) {
        Log.w("FvpPlugin", "static initializer: loadLibrary fvp error: " + e);
    }
  }
}
