# CLI web visits

The CLI implements `visit_web` as an HTTP GET and HTML-to-text extraction, following
OpenCode CLI's separation between fetching a resource and operating a browser.
Windows, Linux and macOS CLI sessions use the same native HTTP visitor. Chrome,
Chromium, a display server and a browser profile are not required.

The public tool parameters and result contract remain the same: custom headers,
user-agent selection, title, metadata, numbered links, optional image links and
cached-link navigation remain available. HTML is rendered as readable text with
headings, lists and tables; scripts are not executed. Relative links are resolved
against the final response URL and the document's `base` element. Plain text,
Markdown, JSON and XML retain their textual content. Declared charsets and Unicode
BOMs are honored; text without a declaration uses UTF-8.

Requests follow HTTP redirects, verify TLS, have a 30-second overall network
budget and accept at most 5 MiB of decoded response data. Compressed responses
are decoded before enforcing that limit. HTTP errors, unsupported binary media,
missing or invalid content types, unsupported charsets and oversized responses
return explicit errors. The existing tool layer stores large extracted content
in VFS and returns its preview and saved path.

For content that requires JavaScript, login or interaction, use the browser
automation tools (`browser_navigate`, `browser_snapshot`, clicks, input and
screenshots). Those tools retain their Chromium Host and browser installation
requirements. Choosing a web fetch does not launch or switch to a browser.
Flutter's existing web visit Hosts are unchanged.

The HTTP implementation is feature-gated as `web-visit` in the native HTTP Host
package and selected explicitly by CLI bootstrap. Shared tool/business code has
no platform branches or new parameters.

## Checks

The native HTTP Host includes regression fixtures for redirects, custom request
headers, final-URL and HTML-base link resolution, script/style exclusion,
optional images, non-HTML text, declared charsets, binary-media rejection,
HTTP errors and body-size enforcement. These checks use local HTTP servers and
do not require an installed browser or an external website.
