// PDM microphone and I2S amplifier share a clock and I2S0 sequentially.
#include "driver/i2s_std.h"
#include "driver/i2s_pdm.h"
#include "driver/gpio.h"
#include "sdkconfig.h"
#include <math.h>
#include "esp_attr.h"
#include "esp_timer.h"
#include <stdatomic.h>
#include <stdlib.h>
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
#include "freertos/queue.h"
#include "freertos/semphr.h"

static atomic_flag audio_owned = ATOMIC_FLAG_INIT;
static atomic_uint microphone_overflows;

static void audio_pins(bool recording) {
    const int pins[] = {CONFIG_OPERIT_AUDIO_CLOCK_GPIO, CONFIG_OPERIT_AUDIO_WS_GPIO,
                        CONFIG_OPERIT_AUDIO_OUTPUT_GPIO};
    for (unsigned i = 0; i < 3; i++) {
        gpio_reset_pin(pins[i]);
        gpio_set_direction(pins[i], GPIO_MODE_OUTPUT);
        gpio_set_level(pins[i], !recording && pins[i] == CONFIG_OPERIT_AUDIO_WS_GPIO);
    }
}
static void audio_release(void) {
    // GPIO21 also drives the panel backlight. Restore its idle high level.
    audio_pins(false);
    atomic_flag_clear(&audio_owned);
}
static bool IRAM_ATTR microphone_overflow(i2s_chan_handle_t channel, i2s_event_data_t *event, void *context) {
    atomic_fetch_add_explicit(&microphone_overflows, 1, memory_order_relaxed);
    return false;
}
// Match Rust CaptureBlock; retain one PDM slot as mono PCM16.
typedef struct {
    int16_t samples[256];
} capture_block_t;
_Static_assert(sizeof(capture_block_t) == 512, "CaptureBlock ABI");
typedef struct {
    i2s_chan_handle_t channel;
    QueueHandle_t blocks;
    SemaphoreHandle_t exited;
    TaskHandle_t task;
    bool enabled;
    atomic_bool stop;
    atomic_int error;
    int16_t input[512];
    capture_block_t output;
} microphone_t;
// Drain hardware at higher priority than Host workflows. The fixed 16-block
// PCM queue stores 256 ms in 8192 bytes; no full recording is retained.
static void microphone_task(void *context) {
    microphone_t *mic = context;
    int64_t previous = esp_timer_get_time();
    unsigned max_gap = 0;
    while (!atomic_load(&mic->stop)) {
        unsigned gap = (unsigned)((esp_timer_get_time() - previous) / 1000);
        if (gap > max_gap) max_gap = gap;
        size_t count = 0;
        esp_err_t err = i2s_channel_read(mic->channel, mic->input, sizeof(mic->input), &count, 100);
        previous = esp_timer_get_time();
        if (atomic_load(&microphone_overflows)) err = -10000 - (int)max_gap;
        if (err == ESP_OK && count != sizeof(mic->input)) err = ESP_ERR_INVALID_SIZE;
        if (err == ESP_OK) {
            for (unsigned i = 0; i < 256; i++)
                mic->output.samples[i] = mic->input[i * 2 + CONFIG_OPERIT_AUDIO_MIC_SLOT];
            if (xQueueSend(mic->blocks, &mic->output, 0) != pdTRUE) err = -20000;
        }
        if (err != ESP_OK) { atomic_store(&mic->error, err); break; }
    }
    xSemaphoreGive(mic->exited);
    vTaskDelete(NULL);
}
void operit_audio_mic_close(void *context) {
    microphone_t *mic = context;
    if (!mic) return;
    atomic_store(&mic->stop, true);
    if (mic->task) xSemaphoreTake(mic->exited, portMAX_DELAY);
    if (mic->channel) {
        if (mic->enabled) i2s_channel_disable(mic->channel);
        i2s_del_channel(mic->channel);
    }
    if (mic->blocks) vQueueDelete(mic->blocks);
    if (mic->exited) vSemaphoreDelete(mic->exited);
    free(mic);
    audio_release();
}
int operit_audio_mic_open(void **result) {
    *result = NULL;
    if (atomic_flag_test_and_set(&audio_owned)) return ESP_ERR_INVALID_STATE;
    audio_pins(true); // Hold amplifier data and WS low during PDM capture.
    microphone_t *mic = calloc(1, sizeof(*mic));
    if (!mic) { audio_release(); return ESP_ERR_NO_MEM; }
    atomic_init(&mic->stop, false);
    atomic_init(&mic->error, ESP_OK);
    esp_err_t err = ESP_ERR_NO_MEM;
    i2s_chan_config_t config = I2S_CHANNEL_DEFAULT_CONFIG(I2S_NUM_0, I2S_ROLE_MASTER);
    config.dma_desc_num = 4;
    config.dma_frame_num = 256;
    err = i2s_new_channel(&config, NULL, &mic->channel);
    if (err != ESP_OK) goto fail;
    i2s_pdm_rx_config_t pdm = {
        .clk_cfg = I2S_PDM_RX_CLK_DEFAULT_CONFIG(16000),
        .slot_cfg = I2S_PDM_RX_SLOT_DEFAULT_CONFIG(I2S_DATA_BIT_WIDTH_16BIT, I2S_SLOT_MODE_STEREO),
        .gpio_cfg = {.clk = CONFIG_OPERIT_AUDIO_CLOCK_GPIO, .din = CONFIG_OPERIT_AUDIO_INPUT_GPIO},
    };
    err = i2s_channel_init_pdm_rx_mode(mic->channel, &pdm);
    if (err != ESP_OK) goto fail;
    // Reserve DMA-capable memory before the bounded ordinary PCM queue.
    mic->blocks = xQueueCreate(16, sizeof(mic->output));
    mic->exited = xSemaphoreCreateBinary();
    if (!mic->blocks || !mic->exited) { err = ESP_ERR_NO_MEM; goto fail; }
    const i2s_event_callbacks_t callbacks = {.on_recv_q_ovf = microphone_overflow};
    atomic_store(&microphone_overflows, 0);
    if (err == ESP_OK) err = i2s_channel_register_event_callback(mic->channel, &callbacks, NULL);
    if (err == ESP_OK) {
        err = i2s_channel_enable(mic->channel);
        mic->enabled = err == ESP_OK;
    }
    if (err == ESP_OK && xTaskCreate(microphone_task, "operit-mic", 3072, mic, 10, &mic->task) != pdPASS)
        err = ESP_ERR_NO_MEM;
    if (err != ESP_OK) goto fail;
    *result = mic;
    return ESP_OK;
fail:
    operit_audio_mic_close(mic);
    return err;
}
int operit_audio_mic_read(void *context, void *buffer, size_t length, size_t *read) {
    microphone_t *mic = context;
    *read = 0;
    if (length != sizeof(mic->output)) return ESP_ERR_INVALID_SIZE;
    esp_err_t err = atomic_load(&mic->error);
    if (err != ESP_OK) return err;
    if (xQueueReceive(mic->blocks, buffer, pdMS_TO_TICKS(100)) != pdTRUE) {
        err = atomic_load(&mic->error);
        return err == ESP_OK ? ESP_ERR_TIMEOUT : err;
    }
    err = atomic_load(&mic->error);
    if (err == ESP_OK) *read = sizeof(mic->output);
    return err;
}
typedef struct {
    i2s_chan_handle_t channel;
    bool enabled;
    int gain_q15;
} speaker_t;
void operit_audio_speaker_close(void *context) {
    speaker_t *speaker = context;
    if (!speaker) return;
    if (speaker->channel) {
        if (speaker->enabled) i2s_channel_disable(speaker->channel);
        i2s_del_channel(speaker->channel);
    }
    free(speaker);
    audio_release();
}
int operit_audio_speaker_open(unsigned rate, void **result) {
    *result = NULL;
    if (rate < 8000 || rate > 48000) return ESP_ERR_INVALID_ARG;
    if (atomic_flag_test_and_set(&audio_owned)) return ESP_ERR_INVALID_STATE;
    audio_pins(true);
    speaker_t *speaker = calloc(1, sizeof(*speaker));
    if (!speaker) { audio_release(); return ESP_ERR_NO_MEM; }
    speaker->gain_q15 = (int)(32768.0f * powf(10.0f, CONFIG_OPERIT_AUDIO_OUTPUT_DB / 20.0f));
    i2s_chan_config_t channel = I2S_CHANNEL_DEFAULT_CONFIG(I2S_NUM_0, I2S_ROLE_MASTER);
    channel.dma_desc_num = 4;
    channel.dma_frame_num = 256;
    channel.auto_clear = true;
    esp_err_t err = i2s_new_channel(&channel, &speaker->channel, NULL);
    if (err != ESP_OK) goto fail;
    i2s_std_config_t standard = {
        .clk_cfg = I2S_STD_CLK_DEFAULT_CONFIG(rate),
        .slot_cfg = I2S_STD_PHILIPS_SLOT_DEFAULT_CONFIG(I2S_DATA_BIT_WIDTH_16BIT, I2S_SLOT_MODE_STEREO),
        .gpio_cfg = {.mclk = I2S_GPIO_UNUSED, .bclk = CONFIG_OPERIT_AUDIO_CLOCK_GPIO,
                     .ws = CONFIG_OPERIT_AUDIO_WS_GPIO, .dout = CONFIG_OPERIT_AUDIO_OUTPUT_GPIO,
                     .din = I2S_GPIO_UNUSED},
    };
    err = i2s_channel_init_std_mode(speaker->channel, &standard);
    if (err != ESP_OK) goto fail;
    err = i2s_channel_enable(speaker->channel);
    speaker->enabled = err == ESP_OK;
    if (err != ESP_OK) goto fail;
    *result = speaker;
    return ESP_OK;
fail:
    operit_audio_speaker_close(speaker);
    return err;
}
int operit_audio_speaker_write(void *context, const void *buffer, size_t length, size_t *written) {
    speaker_t *speaker = context;
    const int16_t *input = buffer;
    int16_t stereo[512];
    *written = 0;
    if (length % sizeof(int16_t) || length > 256 * sizeof(int16_t)) return ESP_ERR_INVALID_SIZE;
    for (unsigned i = 0; i < length / sizeof(int16_t); i++) {
        int16_t sample = (int32_t)input[i] * speaker->gain_q15 / 32768;
        stereo[i * 2] = stereo[i * 2 + 1] = sample;
    }
    size_t at = 0;
    while (at < length * 2) {
        size_t count = 0;
        esp_err_t err = i2s_channel_write(speaker->channel, (uint8_t *)stereo + at,
                                        length * 2 - at, &count, 250);
        if (err != ESP_OK) return err;
        if (!count || count > length * 2 - at) return ESP_ERR_INVALID_SIZE;
        at += count;
    }
    *written = length;
    return ESP_OK;
}
