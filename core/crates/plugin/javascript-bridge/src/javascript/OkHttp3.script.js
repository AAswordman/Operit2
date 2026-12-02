/**
 * OkHttp3 JavaScript API
 *
 * Provides a user-friendly interface for HTTP operations using OkHttp3 under the hood.
 * This API simplifies making HTTP requests with features like:
 * - Method chaining for building requests
 * - Convenient handling of headers and request bodies
 * - Simplified response parsing
 * - Request/response interceptors
 * - Cookie management
 */

// OkHttp3 Client builder wrapper
class OkHttpClientBuilder {
    constructor() {
        this._config = {
            timeouts: {
                connect: 10000,
                read: 30000,
                write: 30000
            },
            followRedirects: true,
            retryOnConnectionFailure: true,
            interceptors: []
        };
    }

    // Set connection timeout
    connectTimeout(timeout) {
        this._config.timeouts.connect = timeout;
        return this;
    }

    // Set read timeout
    readTimeout(timeout) {
        this._config.timeouts.read = timeout;
        return this;
    }

    // Set write timeout
    writeTimeout(timeout) {
        this._config.timeouts.write = timeout;
        return this;
    }

    // Set whether to follow redirects
    followRedirects(follow) {
        this._config.followRedirects = follow;
        return this;
    }

    // Set whether to retry on connection failure
    retryOnConnectionFailure(retry) {
        this._config.retryOnConnectionFailure = retry;
        return this;
    }

    // Add a request interceptor
    addInterceptor(interceptor) {
        if (typeof interceptor === 'function') {
            this._config.interceptors.push(interceptor);
        }
        return this;
    }

    // Build the client
    build() {
        return new OkHttpClient(this._config);
    }
}

// OkHttp3 Client wrapper
class OkHttpClient {
    constructor(config) {
        this._config = config || {
            timeouts: {
                connect: 10000,
                read: 30000,
                write: 30000
            },
            followRedirects: true,
            retryOnConnectionFailure: true,
            interceptors: []
        };
    }

    // Create a request builder
    newRequest() {
        return new RequestBuilder(this);
    }

    // Execute the request
    async execute(request, options) {
        if (options !== undefined && options !== null &&
            (typeof options !== 'object' || Array.isArray(options))) {
            throw new TypeError('HTTP execute options must be an object');
        }
        if (options && options.onIntermediateResult !== undefined &&
            typeof options.onIntermediateResult !== 'function') {
            throw new TypeError('HTTP intermediate-result callback must be a function');
        }
        // Apply interceptors to the request
        let modifiedRequest = request;
        for (const interceptor of this._config.interceptors) {
            modifiedRequest = interceptor(modifiedRequest) || modifiedRequest;
        }

        // Build parameters for the http_request tool
        const params = {
            url: modifiedRequest.url,
            method: modifiedRequest.method,
            headers: JSON.stringify(modifiedRequest.headers),
            body_type: modifiedRequest.bodyType || 'text',
            follow_redirects: this._config.followRedirects,
            connect_timeout: Math.max(1, Math.ceil((this._config.timeouts.connect || 10000) / 1000)),
            read_timeout: Math.max(1, Math.ceil((this._config.timeouts.read || 30000) / 1000)),
            write_timeout: Math.max(1, Math.ceil((this._config.timeouts.write || 30000) / 1000))
        };

        // The structured tool-request walker rejects undefined values, so
        // bodyless requests must omit the field instead of carrying undefined.
        if (modifiedRequest.body !== undefined && modifiedRequest.body !== null) {
            params.body = modifiedRequest.body;
        }
        if (modifiedRequest.tlsProfile !== undefined && modifiedRequest.tlsProfile !== null) {
            params.tls_profile = JSON.stringify(modifiedRequest.tlsProfile);
        }

        if (options && typeof options.onIntermediateResult === 'function') {
            params.stream = true;
            if (typeof globalThis.__operitNativeHttpRequestStructured !== 'function' ||
                typeof globalThis.__operitRegisterHttpStreamCallback !== 'function' ||
                typeof globalThis.__operitUnregisterHttpStreamCallback !== 'function' ||
                typeof globalThis.__operitTakeHttpStreamError !== 'function' ||
                typeof globalThis.__operitInvokeHostAsync !== 'function') {
                throw new Error('Required host binding for streaming HTTP is unavailable');
            }
            const callId = String(globalThis.__operitCurrentCallId);
            const streamId = callId + ':http:' + Date.now().toString(36) + ':' +
                Math.random().toString(36).slice(2);
            globalThis.__operitRegisterHttpStreamCallback(callId, streamId, options.onIntermediateResult);
            try {
                const response = await globalThis.__operitInvokeHostAsync(
                    globalThis.__operitNativeHttpRequestStructured,
                    [streamId, params, callId],
                    function(result) {
                        if (!result || typeof result !== 'object' || typeof result.success !== 'boolean') {
                            throw new TypeError('Streaming HTTP returned an invalid result envelope');
                        }
                        if (!result.success) throw new Error(String(result.message || 'Streaming HTTP failed'));
                        return result.data;
                    }
                );
                const callbackError = globalThis.__operitTakeHttpStreamError(callId, streamId);
                if (callbackError !== undefined && callbackError !== null) {
                    throw new Error(String(callbackError));
                }
                return new Response(response);
            } finally {
                globalThis.__operitUnregisterHttpStreamCallback(callId, streamId);
            }
        }

        // Ordinary OkHttp requests retain the final-result-only tool contract.
        const response = await toolCall({
            name: "http_request",
            params
        });

        // Parse response
        return new Response(response);
    }

    // Shorthand methods
    async get(url, headers) {
        return this.newRequest()
            .url(url)
            .method('GET')
            .headers(headers || {})
            .build()
            .execute();
    }

    async post(url, body, headers) {
        return this.newRequest()
            .url(url)
            .method('POST')
            .headers(headers || {})
            .body(body)
            .build()
            .execute();
    }

    async put(url, body, headers) {
        return this.newRequest()
            .url(url)
            .method('PUT')
            .headers(headers || {})
            .body(body)
            .build()
            .execute();
    }

    async delete(url, headers) {
        return this.newRequest()
            .url(url)
            .method('DELETE')
            .headers(headers || {})
            .build()
            .execute();
    }

    async streamExecute(request, onIntermediateResult) {
        if (typeof onIntermediateResult !== 'function') {
            throw new TypeError('streamExecute requires an intermediate-result callback');
        }
        return this.execute(request, { onIntermediateResult });
    }

    // Create a new client builder
    static newBuilder() {
        return new OkHttpClientBuilder();
    }
}

// Request builder
class RequestBuilder {
    constructor(client) {
        this._client = client;
        this._request = {
            url: '',
            method: 'GET',
            headers: {},
            body: undefined,
            bodyType: 'text',
            formParams: {},
            multipartParams: []
        };
    }

    // Set request URL
    url(url) {
        this._request.url = url;
        return this;
    }

    // Set request method
    method(method) {
        this._request.method = method.toUpperCase();
        return this;
    }

    // Set request headers
    header(name, value) {
        this._request.headers[name] = value;
        return this;
    }

    // Set multiple headers at once
    headers(headers) {
        this._request.headers = { ...this._request.headers, ...headers };
        return this;
    }

    // Set request body
    body(body, type = 'text') {
        this._request.body = body;
        this._request.bodyType = type;
        return this;
    }

    // Set JSON body
    jsonBody(data) {
        this._request.body = JSON.stringify(data);
        this._request.bodyType = 'json';
        this._request.headers['Content-Type'] = 'application/json';
        return this;
    }

    // Add form parameter
    formParam(name, value) {
        this._request.formParams[name] = value;
        this._request.bodyType = 'form';
        this._request.headers['Content-Type'] = 'application/x-www-form-urlencoded';
        return this;
    }

    // Present another program's TLS client (its ClientHello) for this request. The Host
    // speaks HTTP/1.1 with it, and only for a package whose manifest declares
    // network.tls_profiles; the ids are the IANA numbers of the TLS registry.
    tlsProfile(profile) {
        if (!profile || typeof profile !== 'object' || Array.isArray(profile)) {
            throw new TypeError('TLS profile must be an object');
        }
        const ids = (name) => {
            const list = profile[name];
            if (!Array.isArray(list) || list.length === 0 || list.length > 64 ||
                !list.every((id) => Number.isInteger(id) && id >= 0 && id <= 65535)) {
                throw new TypeError('TLS profile ' + name + ' must be a list of 1 to 64 IANA ids');
            }
            return list.slice();
        };
        const alpn = profile.alpn;
        if (!Array.isArray(alpn) || alpn.length !== 1 || alpn[0] !== 'http/1.1') {
            throw new TypeError('TLS profile alpn must be ["http/1.1"]');
        }
        const switches = {};
        for (const name of ['ocspStapling', 'signedCertificateTimestamps', 'grease']) {
            if (typeof profile[name] !== 'boolean') {
                throw new TypeError('TLS profile ' + name + ' must be a boolean');
            }
            switches[name] = profile[name];
        }
        this._request.tlsProfile = Object.assign({
            cipherSuites: ids('cipherSuites'),
            groups: ids('groups'),
            signatureAlgorithms: ids('signatureAlgorithms'),
            alpn: alpn.slice()
        }, switches);
        return this;
    }

    // Add multipart form parameter (for file uploads)
    multipartParam(name, value, contentType) {
        this._request.multipartParams.push({ name, value, contentType });
        this._request.bodyType = 'multipart';
        return this;
    }

    // Finalize and build the request
    build() {
        // Handle form parameters
        if (this._request.bodyType === 'form' && Object.keys(this._request.formParams).length > 0) {
            const formData = Object.entries(this._request.formParams)
                .map(([key, value]) => `${encodeURIComponent(key)}=${encodeURIComponent(value)}`)
                .join('&');
            this._request.body = formData;
        }

        // Handle multipart form data
        if (this._request.bodyType === 'multipart' && this._request.multipartParams.length > 0) {
            // Multipart requests are handled differently - we'll use multipart_request tool
            return {
                execute: async (options) => {
                    if (options !== undefined && options !== null &&
                        (typeof options !== 'object' || Array.isArray(options))) {
                        throw new TypeError('HTTP execute options must be an object');
                    }
                    if (options && options.onIntermediateResult !== undefined) {
                        throw new Error('Multipart HTTP requests do not support streaming callbacks');
                    }
                    const params = {
                        url: this._request.url,
                        method: this._request.method,
                        headers: JSON.stringify(this._request.headers),
                        fields: JSON.stringify(this._request.multipartParams)
                    };
                    const response = await toolCall("multipart_request", params);
                    return new Response(response);
                }
            };
        }

        // Return a request object with an execute method
        return {
            ...this._request,
            execute: async (options) => {
                return await this._client.execute(this._request, options);
            }
        };
    }
}

// Response wrapper
class Response {
    constructor(rawResponse) {
        this.raw = rawResponse;
        this.statusCode = rawResponse.statusCode;
        this.statusMessage = rawResponse.statusMessage;
        this.content = rawResponse.content;
        this.headers = this._parseHeaders(rawResponse.headers);
        this.base64Content = rawResponse.contentBase64;
        this.contentType = rawResponse.contentType;
        this.size = rawResponse.size;
    }

    // Parse headers string into object
    _parseHeaders(headersString) {
        const headers = {};
        try {
            if (typeof headersString === 'string') {
                const headerLines = headersString.split('\n');
                for (const line of headerLines) {
                    const [name, value] = line.split(':', 2);
                    if (name && value) {
                        headers[name.trim()] = value.trim();
                    }
                }
            } else if (typeof headersString === 'object') {
                // Headers might already be an object
                return headersString;
            }
        } catch (e) {
            console.error('Error parsing headers:', e);
        }
        return headers;
    }

    // Parse response as JSON
    json() {
        try {
            return JSON.parse(this.content);
        } catch (e) {
            throw new Error(`Failed to parse response as JSON: ${e.message}`);
        }
    }

    // Parse response as text
    text() {
        return this.content;
    }

    // Get response body as Base64 encoded string
    bodyAsBase64() {
        return this.base64Content;
    }

    // Check if response is successful (status code 2xx)
    isSuccessful() {
        return this.statusCode >= 200 && this.statusCode < 300;
    }
}

// Export the OkHttp client
var OkHttp = {
    newClient: () => OkHttpClient.newBuilder().build(),
    newBuilder: () => OkHttpClient.newBuilder()
};

__operitExpose('OkHttpClientBuilder', OkHttpClientBuilder);
__operitExpose('OkHttpClient', OkHttpClient);
__operitExpose('RequestBuilder', RequestBuilder);
__operitExpose('OkHttp', OkHttp);
