#pragma once
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>
#include <stdatomic.h>
typedef int esp_err_t;
#define ESP_OK 0
#define ESP_ERR_NO_MEM 257
#define ESP_ERR_INVALID_SIZE 258
#define ESP_ERR_TIMEOUT 259
#define ESP_ERR_INVALID_STATE 260
#define ESP_ERR_INVALID_ARG 261
#define IRAM_ATTR
#define pdTRUE 1
#define pdPASS 1
#define portMAX_DELAY 9999
#define pdMS_TO_TICKS(x) (x)
#define I2S_NUM_0 0
#define I2S_DATA_BIT_WIDTH_16BIT 16
#define CONFIG_OPERIT_AUDIO_CLOCK_GPIO 22
#define CONFIG_OPERIT_AUDIO_WS_GPIO 21
#define CONFIG_OPERIT_AUDIO_INPUT_GPIO 35
#define CONFIG_OPERIT_AUDIO_OUTPUT_GPIO 27
#define CONFIG_OPERIT_AUDIO_MIC_SLOT 0
#define CONFIG_OPERIT_AUDIO_OUTPUT_DB -10
#define GPIO_MODE_OUTPUT 1
#define I2S_ROLE_MASTER 1
#define I2S_SLOT_MODE_MONO 1
#define I2S_SLOT_MODE_STEREO 2
#define I2S_STD_SLOT_LEFT 1
#define I2S_STD_SLOT_BOTH 3
#define I2S_GPIO_UNUSED -1
typedef void *i2s_chan_handle_t;
typedef void *TaskHandle_t;
typedef struct { int unused; } i2s_event_data_t;
typedef struct { int dma_desc_num, dma_frame_num; bool auto_clear; } i2s_chan_config_t;
typedef struct { int slot_mode, slot_mask; } slot_t;
typedef struct { int rate; } clock_t_fixture;
typedef struct {
    clock_t_fixture clk_cfg;
    slot_t slot_cfg;
    struct { int mclk,bclk,ws,dout,din; } gpio_cfg;
} i2s_std_config_t;
typedef struct { bool (*on_recv_q_ovf)(i2s_chan_handle_t,i2s_event_data_t*,void*); } i2s_event_callbacks_t;
#define I2S_CHANNEL_DEFAULT_CONFIG(a,b) {4,256,false}
#define I2S_STD_CLK_DEFAULT_CONFIG(rate) {rate}
#define I2S_STD_PHILIPS_SLOT_DEFAULT_CONFIG(bits,mode) {mode,mode==I2S_SLOT_MODE_MONO?I2S_STD_SLOT_LEFT:I2S_STD_SLOT_BOTH}
typedef struct {
    clock_t_fixture clk_cfg;
    slot_t slot_cfg;
    struct {int clk,din;} gpio_cfg;
} i2s_pdm_rx_config_t;
#define I2S_PDM_RX_CLK_DEFAULT_CONFIG(rate) {rate}
#define I2S_PDM_RX_SLOT_DEFAULT_CONFIG(bits,mode) {mode,I2S_STD_SLOT_BOTH}
static int pin_levels[40];
static void gpio_reset_pin(int pin) {(void)pin;}
static void gpio_set_direction(int pin,int mode) {(void)pin;(void)mode;}
static void gpio_set_level(int pin,int value) {pin_levels[pin]=value;}
static int16_t speaker_output[2048];
static size_t speaker_samples;
static int write_failure, write_zero;
typedef struct { unsigned char bytes[512]; } fake_queue;
typedef fake_queue *QueueHandle_t;
typedef int *SemaphoreHandle_t;
static int stage, fail_at, channels, queues, semaphores, tasks, enabled, allocations;
static int dma_bytes, last_dma_bytes, enable_calls, disable_calls, init_step, queue_step;
static unsigned queue_capacity;
static size_t last_read;
static int64_t clock_us;
static void (*task_fn)(void*);
static void *task_context;
static bool fail(void) { return ++stage==fail_at; }
static void *audio_calloc(size_t n,size_t size) { if(fail())return NULL;void*p=calloc(n,size);if(p)allocations++;return p; }
static void audio_free(void*p) { if(p)allocations--;free(p); }
static int i2s_new_channel(const i2s_chan_config_t*c,i2s_chan_handle_t*tx,i2s_chan_handle_t*rx) {
    assert(c->dma_desc_num==4&&c->dma_frame_num==256);
    if(fail())return ESP_ERR_NO_MEM;
    if (tx) { assert(c->auto_clear); *tx=(void*)1; } else *rx=(void*)1;
    channels++;return 0;
}
static int i2s_channel_init_pdm_rx_mode(void*c,const i2s_pdm_rx_config_t*s) {
    assert(c);assert(s->clk_cfg.rate==16000);assert(s->slot_cfg.slot_mode==I2S_SLOT_MODE_STEREO);
    assert(s->gpio_cfg.clk==22&&s->gpio_cfg.din==35);
    assert(pin_levels[21]==0&&pin_levels[27]==0);
    init_step=stage+1;
    if(fail())return ESP_ERR_NO_MEM;dma_bytes=4*256*4;last_dma_bytes=dma_bytes;return 0;
}
static int i2s_channel_init_std_mode(void*c,const i2s_std_config_t*s) {
    assert(c);assert(s->clk_cfg.rate==16000);assert(s->slot_cfg.slot_mode==I2S_SLOT_MODE_STEREO);
    assert(s->gpio_cfg.bclk==22&&s->gpio_cfg.ws==21&&s->gpio_cfg.dout==27);
    if(fail())return ESP_ERR_NO_MEM;dma_bytes=4*256*4;return 0;
}
static int i2s_channel_write(void*c,const void*buffer,size_t n,size_t*count,int timeout) {
    (void)c;(void)timeout;
    if(write_failure)return ESP_ERR_TIMEOUT;
    if(write_zero){*count=0;return 0;}
    // Exercise partial writes; every retry must preserve interleaved PCM.
    size_t take=n>128?128:n;
    memcpy(speaker_output+speaker_samples,buffer,take);
    speaker_samples+=take/2;*count=take;return 0;
}
static QueueHandle_t xQueueCreate(unsigned count,size_t size) {
    assert(size==512);queue_step=stage+1;assert(init_step<queue_step&&dma_bytes==4096);
    if(fail())return NULL;queue_capacity=count;queues++;return calloc(1,sizeof(fake_queue));
}
static SemaphoreHandle_t xSemaphoreCreateBinary(void) {if(fail())return NULL;semaphores++;return calloc(1,sizeof(int));}
static int i2s_channel_register_event_callback(void*c,const i2s_event_callbacks_t*cb,void*ctx) {
    (void)c;(void)ctx;assert(cb->on_recv_q_ovf);return fail()?ESP_ERR_NO_MEM:0;
}
static int i2s_channel_enable(void*c) {(void)c;enable_calls++;if(fail())return ESP_ERR_NO_MEM;enabled++;return 0;}
static int i2s_channel_disable(void*c) {(void)c;assert(enabled==1);disable_calls++;enabled--;return 0;}
static int i2s_del_channel(void*c) {(void)c;channels--;dma_bytes=0;return 0;}
static int xTaskCreate(void(*fn)(void*),const char*name,unsigned stack,void*ctx,int priority,TaskHandle_t*out) {
    (void)name;assert(stack==3072&&priority==10);if(fail())return 0;
    task_fn=fn;task_context=ctx;tasks++;*out=(void*)2;return pdPASS;
}
static void xSemaphoreTake(SemaphoreHandle_t s,int timeout) {(void)timeout;assert(*s==1);}
static void xSemaphoreGive(SemaphoreHandle_t s) {*s=1;}
static void vSemaphoreDelete(SemaphoreHandle_t s) {semaphores--;free(s);}
static void vQueueDelete(QueueHandle_t q) {queues--;free(q);}
static void vTaskDelete(void*t) {(void)t;tasks--;}
static int xQueueSend(QueueHandle_t q,const void*data,int timeout);
static int xQueueReceive(QueueHandle_t q,void*out,int timeout) {(void)timeout;memcpy(out,q->bytes,512);return pdTRUE;}
static int64_t esp_timer_get_time(void) {return clock_us+=16000;}
static int i2s_channel_read(void*c,void*buffer,size_t size,size_t*count,int timeout) {
    (void)c;(void)timeout;assert(size==1024);last_read=size;
    int16_t *p=buffer;for(unsigned i=0;i<256;i++){p[2*i]=(int)i-128;p[2*i+1]=777;}
    *count=size;return 0;
}
