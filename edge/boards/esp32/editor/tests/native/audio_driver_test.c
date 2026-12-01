#include "audio_stubs.h"
#define calloc audio_calloc
#define free audio_free
#include AUDIO_SOURCE
#undef calloc
#undef free
static int xQueueSend(QueueHandle_t q,const void*data,int timeout) {
    (void)timeout;memcpy(q->bytes,data,512);
    atomic_store(&((microphone_t*)task_context)->stop,true);return pdTRUE;
}
static void clean(void) {
    assert(channels==0&&queues==0&&semaphores==0&&tasks==0&&enabled==0&&allocations==0&&dma_bytes==0);
    assert(pin_levels[21]==1&&pin_levels[22]==0&&pin_levels[27]==0);
}
int main(void) {
    audio_pins(false);
    operit_audio_mic_close(NULL);
    // Every allocation, I2S stage and task-creation failure must release ownership.
    for(int f=1;f<=8;f++) {
        stage=0;fail_at=f;void*handle=(void*)99;
        assert(operit_audio_mic_open(&handle)==ESP_ERR_NO_MEM);assert(handle==NULL);clean();
    }
    // Repeated opens recover after failure without leaking DMA, queue or task.
    for(int round=0;round<8;round++) {
        stage=0;fail_at=0;void*handle=NULL;
        assert(operit_audio_mic_open(&handle)==ESP_OK);assert(handle);
        assert(queue_capacity==16&&last_dma_bytes==4096&&sizeof(((microphone_t*)handle)->input)==1024);
        void *other=(void*)99;
        assert(operit_audio_speaker_open(16000,&other)==ESP_ERR_INVALID_STATE&&other==NULL);
        task_fn(task_context);
        capture_block_t block;size_t count=0;
        assert(operit_audio_mic_read(handle,&block,sizeof(block),&count)==0);assert(count==512&&last_read==1024);
        for(unsigned i=0;i<256;i++)assert(block.samples[i]==(int)i-128);
        assert(operit_audio_mic_read(handle,&block,1,&count)==ESP_ERR_INVALID_SIZE&&count==0);
        operit_audio_mic_close(handle);clean();
    }
    for(int f=1;f<=4;f++) {
        stage=0;fail_at=f;void*handle=(void*)99;
        assert(operit_audio_speaker_open(16000,&handle)==ESP_ERR_NO_MEM&&handle==NULL);clean();
    }
    stage=0;fail_at=0;void *speaker=NULL;
    assert(operit_audio_speaker_open(16000,&speaker)==0);
    void *mic=(void*)99;
    assert(operit_audio_mic_open(&mic)==ESP_ERR_INVALID_STATE&&mic==NULL);
    int16_t input[]={32767,-32768,0,1,-1,10000};size_t written=99;
    assert(operit_audio_speaker_write(speaker,input,sizeof(input),&written)==0&&written==sizeof(input));
    for(unsigned i=0;i<6;i++) {
        int16_t expected=(int32_t)input[i]*10362/32768;
        assert(speaker_output[2*i]==expected&&speaker_output[2*i+1]==expected);
    }
    int16_t full[256];
    for(unsigned i=0;i<256;i++)full[i]=(int)i*100-12800;
    speaker_samples=0;
    assert(operit_audio_speaker_write(speaker,full,sizeof(full),&written)==0&&written==sizeof(full));
    assert(speaker_samples==512);
    for(unsigned i=0;i<256;i++) {
        int16_t expected=(int32_t)full[i]*10362/32768;
        assert(speaker_output[2*i]==expected&&speaker_output[2*i+1]==expected);
    }
    assert(operit_audio_speaker_write(speaker,input,1,&written)==ESP_ERR_INVALID_SIZE&&written==0);
    write_failure=1;
    assert(operit_audio_speaker_write(speaker,input,sizeof(input),&written)==ESP_ERR_TIMEOUT&&written==0);
    write_failure=0;write_zero=1;
    assert(operit_audio_speaker_write(speaker,input,sizeof(input),&written)==ESP_ERR_INVALID_SIZE&&written==0);
    write_zero=0;
    operit_audio_speaker_close(speaker);clean();
    assert(operit_audio_speaker_open(1,&speaker)==ESP_ERR_INVALID_ARG&&speaker==NULL);clean();
    assert(disable_calls>0&&enable_calls>=disable_calls);
    return 0;
}
