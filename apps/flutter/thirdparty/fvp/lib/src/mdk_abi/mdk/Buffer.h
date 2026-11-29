/*
 * Copyright (c) 2016-2022 WangBin <wbsecg1 at gmail.com>
 */
#pragma once
#include "global.h"
#include <memory>

MDK_NS_BEGIN
class MDK_NOVTBL Buffer {
public:
    using Byte = uint8_t;
    virtual ~Buffer() = default;
    // TODO: remove data(), only keep constData()?
    virtual Byte* data() { return const_cast<Byte*>(constData());} // TODO: use lock/unlock like MS?
    virtual const Byte* constData() const = 0;
    virtual size_t size() const = 0;
};
using BufferRef = std::shared_ptr<Buffer>;

class BufferView final : public Buffer {
    Byte* const data_; //const Byte* if no writable member \l data() ?
    size_t size_;
public:
    BufferView(Byte* data, size_t size) : data_(data), size_(size) {}
    Byte* data() override { return data_;}
    const Byte* constData() const override { return data_;}
    size_t size() const override { return size_;}
};


class ExternalBuffer final : public Buffer
{
    Byte* const data_; //const Byte* if no writable member \l data() ?
    size_t size_;
    using delete_t = void(*)(void*);
    delete_t free_;
public:
    ExternalBuffer(Byte* data, size_t size, delete_t&& freeFunc) : data_(data), size_(size), free_(freeFunc) {}
    ~ExternalBuffer() override {
        if (free_)
            free_(data_);
    }

    Byte* data() override { return data_;}
    const Byte* constData() const override { return data_;}
    size_t size() const override { return size_;}
};

// Buffer2D: stride
/*!
 * \brief The Buffer2D class
 */
class MDK_NOVTBL Buffer2D : public Buffer
{
public:
    virtual size_t stride() const = 0;
};
using Buffer2DRef = std::shared_ptr<Buffer2D>;

class Buffer2DView final : public Buffer2D
{
    Byte* const data_; // const Byte* if no writable member \l data() ?
    size_t size_;
    size_t stride_;
public:
    Buffer2DView(int stride, int height, Byte* data = nullptr) : data_(data), size_(stride*height), stride_(stride) {}
    const Byte* constData() const override { return data_;}
    size_t size() const override { return size_;}
    size_t stride() const override { return stride_;}
};
MDK_NS_END
