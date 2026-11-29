/*
 * Copyright (c) 2016-2026 WangBin <wbsecg1 at gmail.com>
 * AI participated
 */
#pragma once
#include "VideoFormat.h"
#include <vector>

struct ID3D11Device;
struct IDirect3DSurface9;
struct ID3D11DeviceChild;
struct ID3D11Texture2D;
struct ID3D12Resource;

MDK_NS_BEGIN
struct ColorDisplayDesc;

class MDK_API MDK_NOVTBL NativeVideoBuffer
{
public:
    enum Type : int8_t {
        Original, // address of original buffer/surface object, the same as opauqe object in NativeVideoBufferPool::getBuffer(). used by encoders etc. TODO: includes device/display/context info?
        HostMemory,
        GLTexture,
        D3D11Texture,
        MetalTexture,
        VulkanImage,
        D3D12Texture,
        SharedHandle, // map as handles, with requsted flags(shader resource, render target etc.). if null output(no shareable, no flags), user provides handles, map will copy resource to handles
        CUDA,
        User = -1
    };
    struct GLTextureArray {
        bool always_rg = false; // ANGLE d3d11 nv12 texture is always in rg format, even if no texture_rg extension in es2(d3d11 feature level 9)
        int target = 0;
        unsigned id[4] = {}; // TODO: std::array to support copy
        // texture transform matrix, stores in column-major order. can not be GL_TEXTURE_RECTANGLE because each plane has different size and not normalized
        float transform[16] = { 1, 0, 0, 0,
                                0, 1, 0, 0,
                                0, 0, 1, 0,
                                0, 0, 0, 1};

        // test_set_glctx: check if gl context is the same as previously one, and update the context value. returns true if same, and previous texture can be reused
        template<typename T>
        bool test_set_glctx(T c) {
            const auto v = (void*)(intptr_t)c;
            if (glctx == v)
                return true;
            glctx = v;
            return false;
        }
private:
        // MUST check context before reuse. If null or share_group are different, remapping is required. TODO: sharing the mapped texture in shared contexts may not work
        void* glctx = nullptr;
    };

    struct D3D11Textures {
        ID3D11Texture2D* tex[3] = {};
        // TODO: arrayIndex: even for internal created tex, can be array
        // TODO: tex count
        int count = 0; // count of textures
        int subresource = 0;
        void* sharedFenceHandle = nullptr; // shared fence handle for cross device synchronization
        uint64_t fenceValue = 0; // fence value for current frame
    };

    struct D3D12Textures {
        ID3D12Resource* tex[3] = {}; // 3 planes at most. mostly for cuda interop
        int count = 0; // count of textures
        int subresource = 0;
        //uint32_t state = 0;
    };
    /*
       input data[i] null: filled with address of plane i data. memory may be allocated and managed internally if necessary
       TODO: input data[i] not null: copy to data[i]
     */
    struct MemoryArray {
        void* data[4] = {};
    };

    struct MetalTextures {
        void* tex[3] = {};
    };

    struct VkImages {
        void* tex[3] = {};
    };

    // requested or result parameters for mapping. requested parameters can be ignored if not supported
    struct MapParameter {
        // set a valid format to request the result format
        // Unknown out/result format implies previous mapped array is used, no actual mapping happened
        PixelFormat format = PixelFormat::Unknown;
        // 0<=width|height<=2 as out(result) parameter: right shift of frame size
        // width/height/stride can be out(result)
        // usually width[0]/height[0] MUST be set(even though may work without it, but required by cuda, d3d11 etc.)
        int width[4] = {-1, -1, -1, -1};
        int height[4] = {-1, -1, -1, -1};
        // 0<stride<=8(4 for 8bit, 8 for 16bit) for out: width[i]*stride[i]
        int stride[4] = {};

// hdr: in/out. in == out != null indicates hdr is applied
        ColorDisplayDesc* color_desc = nullptr;
/*
  \brief user_data
  map to d3d11: ID3D11Device*
  map to d3d12: ID3D12CommandQueue*
  map to metal: id<MTLDevice>
  TODO: gl native context handle, and use context::current(nativeHandle)
*/
        void* user_data = nullptr;

        enum CpuFlag : uint8_t {
            None = 0,
            Read = 1,
            Write = 2,
        };

        CpuFlag cpu_flags = CpuFlag::None;
// Out: map implementations set true when the mapped image requires RGB sampling.
// False preserves automatic sampler selection; it does not guarantee YUV storage.
        bool rgb_sampler = false;
    };

    virtual ~NativeVideoBuffer() = default;
    /*!
     * \return GLTextureArray* for GLTexture type, MemoryArray* for HostMemory type. NativeVideoBuffer has the ownership
     * The implementation can return the same value without actual mapping if map of type is already called and the result
     * is still valid after unmap(). (any exception?)
     * \param mp in/out parameter as requested/result parameter. It's untouched for remap optimization
     * TODO: if mp is null, no actual mapping, only returns the MapParameter* with correct values re
     */
    virtual void* map(Type type, MapParameter* mp) = 0;
    // TODO: unmap in dtor instead of after rendering to reduce mapping the same frame? what about thread and context? If thread is always rendering thread, contexts must be shared, otherwise remap
    /*!
      \brief unmap
      finish the mapping and release resources, e.g. mapped host memory
      some backends support persistent map, i.e. the mapped address keeps valid even if unmap() is called, then code will be simpler
     */
    virtual void unmap(Type) {}

    // Direct-to-display buffers can present themselves without going through a renderer.
    // Other buffer types do not have a direct presentation operation.
    virtual bool present() { return false; }

    virtual bool refCounted() const {return true;} // vaapi is false on some OS versions?

    virtual Type type() const { return Type::Original;}
};
typedef std::shared_ptr<NativeVideoBuffer> NativeVideoBufferRef;

struct DX11Resource {
    ID3D11DeviceChild* resource = nullptr;  // ID3D11Texture2D or ID3D11VideoDecoderOutputView as input, ID3D11Texture2D as output
    int subResource = 0;                    // subresource index for texture array, 0 otherwise. if creating textures(planes) internally is required, it's the array size of each plane
    ID3D11Texture2D* plane[4] = {};         // ID3D11Texture2D for each plane. plane[0] == resource. usually each plane is an array indexed by subResource
    int planeCount = 0;                     // plane count
};

struct DX9Resource {
    IDirect3DSurface9* surface = nullptr;
};

struct CUDAResource {
    void* ptr[4] = {}; // CUdeviceptr. ptr[0] can be null, others can
    int width;   // can't be 0
    int height;  // can't be 0
    int stride[4] = {}; // can be 0
    PixelFormat format = PixelFormat::Unknown; // can't be unknown
    void* context = {}; // CUcontext, can be null
    void* stream = {};  // CUstream, can be null
    std::function<void()> unref = {};
};

#ifndef VA_VERSION
typedef unsigned int VASurfaceID;
typedef void* VADisplay;
#endif
typedef struct VAAPIResource {
    VASurfaceID surface = 0;
    VADisplay display = nullptr;
    void* x11Display = nullptr; // usually set by global option
    // surface is not ref counted, so unref() is required
    std::function<void()> unref = {};
} VAAPIResource;

/*!
 * Always use shared_ptr<NativeVideoBufferPool> in the decoder. Pool will be destroyed when no decoder and frame/nativebuffer uses it.
 * You may need std::static_pointer_cast to cast from shared_ptr<NativeVideoBufferPool> to shared_ptr of derived class
 */
class MDK_API MDK_NOVTBL NativeVideoBufferPool : public std::enable_shared_from_this<NativeVideoBufferPool> {
public:
    using Ptr = std::shared_ptr<NativeVideoBufferPool>;
    static bool registerOnce(const char* name, std::function<std::shared_ptr<NativeVideoBufferPool>()>&& creator);
    static const std::vector<std::string>& registered();
    static Ptr create(const char* name);
    virtual ~NativeVideoBufferPool();
/*!
  \brief setOption
  set user provided resource, e.g. device, context, commandQueue(cuStream)
  \param name resource name. null: set from global options
  \param value resource value. value type varies, usually is char* or void*, but not int*
*/
    virtual void setNativeResource([[maybe_unused]]const char* name, [[maybe_unused]]const void* value) {};
    // name: resource name, nullptr to get default resource. "names" to get a char*[] of names ends with null, names can be set by setNativeResource() with char* value type
    virtual void* nativeResource(const char* /*name*/ = nullptr) {return nullptr;}
    /*!
     * \brief getBuffer
     * buffers share the same pool resources. 1 pool per decoder. returned buffer is tracked if use getTracked() internally
     * \param opaque usually platform dependent resources, e.g. DX11Resource*. see glva.h
     * \param cleanup callback invoked when NativeVideoBuffer is to be destroyed
     Limitations:
     - opaque buffer MUST comes from the same source, e.g. the same hw decoder, d3d device, android surface, etc.
     - map() is not safe in some implementations for now
     - assume buffer parameters do not change: pixel format, width, height, stride etc.
     */
    virtual NativeVideoBufferRef getBuffer(void* opaque, std::function<void()> cleanup = nullptr) = 0;
/*!
  \brief getBuffer
  Get a buffer from pool. Used for video decoder direct rendering. Returned buffer MUST support mapping to host memory with cpu write access.
*/
    virtual NativeVideoBufferRef getBuffer(const VideoFormat& fmt, int width, int height, int row_align[4]) {
        return nullptr;
    }
protected:
    NativeVideoBufferPool();
    NativeVideoBufferRef getTracked();
private:
// createBuffer: required by getTracked()
    virtual NativeVideoBuffer* createBuffer() { return nullptr;}
// createBuffer: required by getTracked(), when tracked buffer returned to pool
    virtual void recycleBuffer(NativeVideoBuffer*) {}
    //virtual bool ensureResources() = 0;
    // virtual glTextureParameters(...);

    class Private;
    std::unique_ptr<Private> d;
};
typedef std::shared_ptr<NativeVideoBufferPool> NativeVideoBufferPoolRef;
MDK_NS_END
#undef INIT_LIST_ARGS