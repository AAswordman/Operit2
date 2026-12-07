use std::sync::Arc;

use operit_host_api::{
    AudioPlaybackHost, AudioPlaybackStatus, HostResult, MusicPlaybackRequest, MusicPlaybackStatus,
};

pub type AppleAudioPlayer = Arc<dyn Fn(&str) -> HostResult<AudioPlaybackStatus> + Send + Sync>;
pub type AppleMusicPlayer =
    Arc<dyn Fn(AppleMusicCommand) -> HostResult<MusicPlaybackStatus> + Send + Sync>;

pub enum AppleMusicCommand {
    Play(MusicPlaybackRequest),
    Pause,
    Resume,
    Stop,
    Seek(i64),
    SetVolume(f64),
    Status,
}

#[derive(Clone)]
pub struct AppleAudioPlaybackHost {
    player: AppleAudioPlayer,
    musicPlayer: AppleMusicPlayer,
}

impl AppleAudioPlaybackHost {
    pub fn fromPlayers(player: AppleAudioPlayer, musicPlayer: AppleMusicPlayer) -> Self {
        Self {
            player,
            musicPlayer,
        }
    }
}

#[operit_host_api::async_trait]
impl AudioPlaybackHost for AppleAudioPlaybackHost {
    async fn playAudio(&self, path: &str) -> HostResult<AudioPlaybackStatus> {
        (self.player)(path)
    }

    async fn playMusic(&self, request: MusicPlaybackRequest) -> HostResult<MusicPlaybackStatus> {
        (self.musicPlayer)(AppleMusicCommand::Play(request))
    }

    async fn pauseMusic(&self) -> HostResult<MusicPlaybackStatus> {
        (self.musicPlayer)(AppleMusicCommand::Pause)
    }

    async fn resumeMusic(&self) -> HostResult<MusicPlaybackStatus> {
        (self.musicPlayer)(AppleMusicCommand::Resume)
    }

    async fn stopMusic(&self) -> HostResult<MusicPlaybackStatus> {
        (self.musicPlayer)(AppleMusicCommand::Stop)
    }

    async fn seekMusic(&self, positionMs: i64) -> HostResult<MusicPlaybackStatus> {
        (self.musicPlayer)(AppleMusicCommand::Seek(positionMs))
    }

    async fn setMusicVolume(&self, volume: f64) -> HostResult<MusicPlaybackStatus> {
        (self.musicPlayer)(AppleMusicCommand::SetVolume(volume))
    }

    async fn musicStatus(&self) -> HostResult<MusicPlaybackStatus> {
        (self.musicPlayer)(AppleMusicCommand::Status)
    }
}
