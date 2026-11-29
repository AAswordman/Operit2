/*
 * Copyright (c) 2019-2026 WangBin <wbsecg1 at gmail.com>
 */
#pragma once
#include "global.h"
#include <string>

// TODO: list properties
MDK_NS_BEGIN
/*!
  rules:
  - internal properties should start with dot ".", like hidden file on unix
 */
class MDK_API MDK_NOVTBL Property
{
public:
    virtual ~Property();

    Property& set(const std::string& key, const std::string& value);
/*!
  \brief get
  \return ref to the value of key. empty string if not found
  TODO: return optional, then use optional.value() for ref, value_or() for copy
*/
    const std::string& get(const std::string& key) const;

/*!
  \brief get_or
  \return copy of the value of key. defaultValue if not found
*/
    std::string get_or(const std::string& key, const std::string& defaultValue = std::string()) const;

/*!
  \brief set
  set a pod object binary data as property value
  T: pod type
*/
    // T: pod type
    template<typename T, std::enable_if_t<!std::is_convertible_v<T, std::string> && std::is_class_v<T> && std::is_standard_layout_v<T>, bool> = true>
    Property& set(const std::string& key, const T& value) {
        return set(key, std::string((char*)&value, sizeof(T)));
    }

    template<typename T, std::enable_if_t<!std::is_convertible_v<T, std::string> && std::is_class_v<T> && std::is_standard_layout_v<T>, bool> = true>
    T get(const std::string& key, const T& defaultV = T{}) const {
        const auto s = get_or(key, std::string((char*)&defaultV, sizeof(defaultV)));
        auto pv = (T*)&s[0];
        return *pv;
    }

    template<typename T, std::enable_if_t<std::is_arithmetic_v<T>, bool> = true>
    Property& set(const std::string& key, T value) {
        return set(key, std::to_string(value));
    }

    Property& setProperty(const std::string& key, const std::string& value) {
        return set(key, value);
    }

/*!
  \brief property
  \return empty string if not found
*/
    const std::string& property(const std::string& key) const {
        return get(key);
    }

    std::string property_or(const std::string& key, const std::string& defaultValue = std::string()) const {
        return get_or(key, defaultValue);
    }
/*!
  \brief parse
  parse and apply a list of properties in `opts`
  \param opts in form of "key0=value1:key2=value2:..."
 */
    void parse(const char* opts, char delimiter = ':');
/*!
  \brief forEach
  iterate all properties, breaks if callback returns false
*/
    void forEach(std::function<bool(const std::string&, const std::string&)>&& cb) const;
protected:
    Property();
/*!
  \brief onPropertyChanged
  called before setting a new value. the old value can be read by get(key)/property(key)
*/
// onPropertyChanged: a decoder class can apply the property on the fly if possible, e.g. ffmpeg dict/options, mft/vt "copy" property
    virtual void onPropertyChanged(const std::string& /*key*/, const std::string& /*value*/) {}

private:
    class Private;
    std::unique_ptr<Private> d;
};
MDK_NS_END