/**
 * Type definitions for OkHttp3 JavaScript API
 * 
 * This file provides TypeScript declarations for the OkHttp wrapper,
 * enabling code completion and type checking when using the API.
 */

/**
 * Configuration options for OkHttpClient
 */
export interface OkHttpConfig {
    timeouts: {
        connect: number;
        read: number;
        write: number;
    };
    followRedirects: boolean;
    retryOnConnectionFailure: boolean;
    interceptors: Array<(request: HttpRequest) => HttpRequest | void>;
}

/**
 * HTTP request representation
 */
/**
 * The parts of a TLS ClientHello a TLS library lets its caller choose, as the client
 * being imitated sends them. See https://www.iana.org/assignments/tls-parameters/.
 */
export interface TlsProfile {
    /** TLS cipher suites by IANA id, in the order they are offered. */
    cipherSuites: number[];
    /** Key exchange groups (named groups) by IANA id, in the order they are offered. */
    groups: number[];
    /** Signature algorithms offered for the peer's certificate, in order. */
    signatureAlgorithms: number[];
    /** ALPN protocol ids; HTTP/1.1 alone: ["http/1.1"]. */
    alpn: string[];
    /** Ask for a stapled OCSP response (the status_request extension). */
    ocspStapling: boolean;
    /** Ask for signed certificate timestamps (the sct extension). */
    signedCertificateTimestamps: boolean;
    /** Send GREASE values. */
    grease: boolean;
}

export interface HttpRequest {
    url: string;
    method: string;
    headers: Record<string, string>;
    body?: any;
    bodyType?: 'text' | 'json' | 'form' | 'multipart' | 'base64';
    formParams?: Record<string, string>;
    multipartParams?: Array<{ name: string; value: string; contentType?: string }>;
    /** Executes an HTTP request; streaming callbacks are limited to registered provider runtimes. */
    execute(options?: OkHttpExecuteOptions): Promise<OkHttpResponse>;
}

export interface HttpStreamEvent {
    /** Response headers are delivered before any body chunk. */
    type: 'response_started' | 'chunk';
    url: string;
    statusCode?: number;
    statusMessage?: string;
    headers?: Record<string, string>;
    contentType?: string;
    chunk?: string;
    chunkIndex?: number;
    receivedBytes?: number;
}

export interface OkHttpExecuteOptions {
    /** Receives response metadata and UTF-8 body chunks in order. Available to registered Core provider runtimes. */
    onIntermediateResult?: (event: HttpStreamEvent) => void;
}

/**
 * HTTP response representation
 */
export interface OkHttpResponse {
    /**
     * The raw response data
     */
    raw: HttpResponseData;

    /**
     * HTTP status code
     */
    statusCode: number;

    /**
     * HTTP status message
     */
    statusMessage: string;

    /**
     * Response headers
     */
    headers: Record<string, string>;

    /**
     * Response content as string
     */
    content: string;

    /**
     * Content-Type header value
     */
    contentType: string;

    /**
     * Size of the response content in bytes
     */
    size: number;

    /**
     * Parse response body as JSON
     */
    json(): any;

    /**
     * Get response body as text
     */
    text(): string;

    /**
     * Get response body as Base64 encoded string
     */
    bodyAsBase64(): string;

    /**
     * Check if response was successful (status 200-299)
     */
    isSuccessful(): boolean;
}

/**
 * OkHttpClientBuilder class for configuring a client
 */
export declare class OkHttpClientBuilder {
    /**
     * Set the connection timeout in milliseconds
     */
    connectTimeout(timeout: number): OkHttpClientBuilder;

    /**
     * Set the read timeout in milliseconds
     */
    readTimeout(timeout: number): OkHttpClientBuilder;

    /**
     * Set the write timeout in milliseconds
     */
    writeTimeout(timeout: number): OkHttpClientBuilder;

    /**
     * Configure whether to follow redirects
     */
    followRedirects(follow: boolean): OkHttpClientBuilder;

    /**
     * Configure whether to retry on connection failure
     */
    retryOnConnectionFailure(retry: boolean): OkHttpClientBuilder;

    /**
     * Add a request interceptor
     */
    addInterceptor(interceptor: (request: HttpRequest) => HttpRequest | void): OkHttpClientBuilder;

    /**
     * Build the configured client
     */
    build(): OkHttpClient;
}

/**
 * OkHttpClient class for executing HTTP requests
 */
export declare class OkHttpClient {
    /**
     * Create a new request builder
     */
    newRequest(): RequestBuilder;

    /**
     * Execute an HTTP request
     */
    execute(request: HttpRequest, options?: OkHttpExecuteOptions): Promise<OkHttpResponse>;

    /**
     * Shorthand method for GET requests
     */
    get(url: string, headers?: Record<string, string>): Promise<OkHttpResponse>;

    /**
     * Shorthand method for POST requests
     */
    post(url: string, body: any, headers?: Record<string, string>): Promise<OkHttpResponse>;

    /**
     * Shorthand method for PUT requests
     */
    put(url: string, body: any, headers?: Record<string, string>): Promise<OkHttpResponse>;

    /**
     * Shorthand method for DELETE requests
     */
    delete(url: string, headers?: Record<string, string>): Promise<OkHttpResponse>;

    /** Requires a callback and uses the provider-only streamed response transport. */
    streamExecute(request: HttpRequest, onIntermediateResult: (event: HttpStreamEvent) => void): Promise<OkHttpResponse>;

    /**
     * Create a new client builder
     */
    static newBuilder(): OkHttpClientBuilder;
}

/**
 * RequestBuilder class for building HTTP requests
 */
export declare class RequestBuilder {
    /**
     * Set the request URL
     */
    url(url: string): RequestBuilder;

    /**
     * Set the HTTP method
     */
    method(method: string): RequestBuilder;

    /**
     * Set a single header
     */
    header(name: string, value: string): RequestBuilder;

    /**
     * Set multiple headers
     */
    headers(headers: Record<string, string>): RequestBuilder;

    /**
     * Set the request body
     */
    body(body: any, type?: 'text' | 'json' | 'form' | 'multipart' | 'base64'): RequestBuilder;

    /**
     * Set the request body as JSON
     */
    jsonBody(data: any): RequestBuilder;

    /**
     * Add a form parameter
     */
    formParam(name: string, value: string): RequestBuilder;

    /**
     * Present another program's TLS client (its ClientHello) for this request. The Host
     * speaks HTTP/1.1 with it, and only for a package whose manifest declares
     * network.tls_profiles.
     * @param profile The ClientHello as the imitated client sends it: IANA ids in order.
     */
    tlsProfile(profile: TlsProfile): RequestBuilder;

    /**
     * Add a multipart form parameter
     */
    multipartParam(name: string, value: string, contentType?: string): RequestBuilder;

    /**
     * Build the HTTP request
     */
    build(): HttpRequest;
}

/**
 * Global OkHttp object
 */
export declare const OkHttp: {
    /**
     * Create a new client with default configuration
     */
    newClient(): OkHttpClient;

    /**
     * Create a new client builder
     */
    newBuilder(): OkHttpClientBuilder;
}; 
