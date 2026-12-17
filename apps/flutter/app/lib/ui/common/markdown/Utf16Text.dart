/// Replaces unpaired UTF-16 surrogates before text reaches Flutter paragraph layout.
String sanitizeUtf16(String value) {
  StringBuffer? buffer;
  var start = 0;
  for (var index = 0; index < value.length; index++) {
    final unit = value.codeUnitAt(index);
    if (unit < 0xD800 || unit > 0xDFFF) continue;
    if (unit <= 0xDBFF &&
        index + 1 < value.length &&
        value.codeUnitAt(index + 1) >= 0xDC00 &&
        value.codeUnitAt(index + 1) <= 0xDFFF) {
      index++;
      continue;
    }
    buffer ??= StringBuffer();
    buffer.write(value.substring(start, index));
    buffer.write('\uFFFD');
    start = index + 1;
  }
  if (buffer == null) return value;
  buffer.write(value.substring(start));
  return buffer.toString();
}
