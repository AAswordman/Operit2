/*
 * Copyright (c) 2026 WangBin <wbsecg1 at gmail.com>
 */
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.
#include "include/fvp/fvp_plugin.h"
#include <napi/native_api.h>
#include <native_window/external_window.h>
#include <rawfile/raw_file_manager.h>
#include <mdk/Player.h>
#include <bundle/native_interface_bundle.h>
#include <atomic>
#include <cstdlib>
#include <cstring>
#include <iostream>
#include <unordered_map>
#include "live_decoder_oh.h"

using namespace std;

class TexturePlayer final : public mdk::Player {
public:
    explicit TexturePlayer(int64_t handle)
        : mdk::Player(reinterpret_cast<mdkPlayerAPI*>(handle))
    {}

    int width = 0;
    int height = 0;
    OHNativeWindow* window = nullptr;
    int64_t liveHandle = 0;
};

static unordered_map<int64_t, shared_ptr<TexturePlayer>> players;
static_assert(atomic<const char*>::is_always_lock_free);
static atomic<const char*> applicationName{nullptr};

/// Retains the real owner bundle name before Dart can initialize MDK licensing.
static napi_value NativeSetApplicationName(napi_env env, napi_callback_info info)
{
    size_t argc = 1, length = 0;
    napi_value argument = nullptr;
    if (napi_get_cb_info(env, info, &argc, &argument, nullptr, nullptr) != napi_ok || argc != 1 ||
        napi_get_value_string_utf8(env, argument, nullptr, 0, &length) != napi_ok || !length || length > 255) {
        napi_throw_error(env, nullptr, "FVP requires its owner application name");
        return nullptr;
    }
    auto name = static_cast<char*>(malloc(length + 1));
    if (!name || napi_get_value_string_utf8(env, argument, name, length + 1, &length) != napi_ok) {
        free(name);
        napi_throw_error(env, nullptr, "Cannot retain the FVP owner application name");
        return nullptr;
    }
    const char* previous = nullptr;
    if (!applicationName.compare_exchange_strong(previous, name)) {
        const bool same = strcmp(previous, name) == 0;
        free(name);
        if (!same) napi_throw_error(env, nullptr, "FVP application identity cannot change");
    }
    return nullptr;
}

/// Supplies only MDK's renamed lookup with a caller-owned copy of the true bundle name.
extern "C" __attribute__((visibility("default")))
OH_NativeBundle_ApplicationInfo FV_NativeBundle_GetCurrentApplicationInfo()
{
    const auto name = applicationName.load();
    if (!name) abort();
    // MDK uses the bundle name for licensing and discards the fingerprint.
    return {strdup(name), nullptr};
}

// nativeSetSurface(playerHandle: number, texId: number, surfaceId: number, w: number, h: number): void
static napi_value NativeSetSurface(napi_env env, napi_callback_info info)
{
    size_t argc = 5;
    napi_value args[5];
    napi_get_cb_info(env, info, &argc, args, nullptr, nullptr);

    int64_t playerHandle = 0;
    napi_get_value_int64(env, args[0], &playerHandle);

    int64_t texId = 0;
    napi_get_value_int64(env, args[1], &texId);

    int64_t surfaceId = 0;
    napi_get_value_int64(env, args[2], &surfaceId);

    int32_t w = 0, h = 0;
    napi_get_value_int32(env, args[3], &w);
    napi_get_value_int32(env, args[4], &h);

    if (!playerHandle || !surfaceId) {
        if (auto it = players.find(texId); it != players.end()) {
            auto& player = it->second;
            if (player->liveHandle) fvp::live::detach(player->liveHandle);
            player->updateNativeSurface(nullptr);
            if (player->window) {
                OH_NativeWindow_DestroyNativeWindow(player->window);
                player->window = nullptr;
            }
            players.erase(it);
        } else {
            clog << "FvpPlugin: player not found (already removed?) for texId " << texId << endl;
        }
        return nullptr;
    }

    auto player = make_shared<TexturePlayer>(playerHandle);
    player->width = w;
    player->height = h;

    OHNativeWindow* window = nullptr;
    int32_t ret = OH_NativeWindow_CreateNativeWindowFromSurfaceId(static_cast<uint64_t>(surfaceId), &window);
    if (ret != 0 || !window) {
        clog << "FvpPlugin: OH_NativeWindow_CreateNativeWindowFromSurfaceId failed: " << ret << endl;
        return nullptr;
    }

    player->window = window;
    if (fvp::live::exists(playerHandle)) {
        auto decoder = make_unique<fvp::live::OhDecoder>(playerHandle, window, w, h);
        if (!fvp::live::attach(playerHandle, std::move(decoder))) {
            OH_NativeWindow_DestroyNativeWindow(window);
            napi_throw_error(env, "decoder", "Could not attach the direct hardware decoder");
            return nullptr;
        }
        player->liveHandle = playerHandle;
    } else {
        player->updateNativeSurface(window, w, h);
    }
    players[texId] = player;

    return nullptr;
}

// nativeSetResourceManager(resourceManager: object): void
// Converts an OHOS ResourceManager object to native pointer and passes it to MDK.
static napi_value NativeSetResourceManager(napi_env env, napi_callback_info info)
{
    size_t argc = 1;
    napi_value args[1];
    napi_get_cb_info(env, info, &argc, args, nullptr, nullptr);

    NativeResourceManager* nativeRm = OH_ResourceManager_InitNativeResourceManager(env, args[0]);
    if (nativeRm) {
        mdk::SetGlobalOption("resourceManager", nativeRm);
    }
    return nullptr;
}

static napi_value Init(napi_env env, napi_value exports)
{
    napi_property_descriptor desc[] = {
        { "nativeSetApplicationName", nullptr, NativeSetApplicationName, nullptr, nullptr, nullptr, napi_default, nullptr },
        { "nativeSetSurface", nullptr, NativeSetSurface, nullptr, nullptr, nullptr, napi_default, nullptr },
        { "nativeSetResourceManager", nullptr, NativeSetResourceManager, nullptr, nullptr, nullptr, napi_default, nullptr },
    };
    napi_define_properties(env, exports, sizeof(desc) / sizeof(desc[0]), desc);

    return exports;
}

NAPI_MODULE(fvp, Init)

extern "C" bool MdkIsEmulator()
{
    return false;
}

extern "C" void* MdkGetPlayerVid(int64_t tex_id)
{
    if (tex_id < 0)
        return nullptr;
    if (const auto it = players.find(tex_id); it != players.end()) {
        return it->second->window;
    }
    return nullptr;
}
