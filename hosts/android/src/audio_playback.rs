use std::sync::Arc;

use operit_host_api::{
    AudioPlaybackHost, AudioPlaybackStatus, HostResult, MusicPlaybackRequest, MusicPlaybackStatus,
};

pub type AndroidAudioPlayer = Arc<dyn Fn(&str) -> HostResult<AudioPlaybackStatus> + Send + Sync>;
pub type AndroidMusicPlayer =
    Arc<dyn Fn(AndroidMusicCommand) -> HostResult<MusicPlaybackStatus> + Send + Sync>;

pub enum AndroidMusicCommand {
    Play(MusicPlaybackRequest),
    Pause,
    Resume,
    Stop,
    Seek(i64),
    SetVolume(f64),
    Status,
}

#[derive(Clone)]
pub struct AndroidAudioPlaybackHost {
    player: AndroidAudioPlayer,
    musicPlayer: AndroidMusicPlayer,
}

impl AndroidAudioPlaybackHost {
    pub fn fromPlayers(player: AndroidAudioPlayer, musicPlayer: AndroidMusicPlayer) -> Self {
        Self {
            player,
            musicPlayer,
        }
    }
}

#[operit_host_api::async_trait]
impl AudioPlaybackHost for AndroidAudioPlaybackHost {
    async fn playAudio(&self, path: &str) -> HostResult<AudioPlaybackStatus> {
        (self.player)(path)
    }

    async fn playMusic(&self, request: MusicPlaybackRequest) -> HostResult<MusicPlaybackStatus> {
        (self.musicPlayer)(AndroidMusicCommand::Play(request))
    }

    async fn pauseMusic(&self) -> HostResult<MusicPlaybackStatus> {
        (self.musicPlayer)(AndroidMusicCommand::Pause)
    }

    async fn resumeMusic(&self) -> HostResult<MusicPlaybackStatus> {
        (self.musicPlayer)(AndroidMusicCommand::Resume)
    }

    async fn stopMusic(&self) -> HostResult<MusicPlaybackStatus> {
        (self.musicPlayer)(AndroidMusicCommand::Stop)
    }

    async fn seekMusic(&self, positionMs: i64) -> HostResult<MusicPlaybackStatus> {
        (self.musicPlayer)(AndroidMusicCommand::Seek(positionMs))
    }

    async fn setMusicVolume(&self, volume: f64) -> HostResult<MusicPlaybackStatus> {
        (self.musicPlayer)(AndroidMusicCommand::SetVolume(volume))
    }

    async fn musicStatus(&self) -> HostResult<MusicPlaybackStatus> {
        (self.musicPlayer)(AndroidMusicCommand::Status)
    }
}
