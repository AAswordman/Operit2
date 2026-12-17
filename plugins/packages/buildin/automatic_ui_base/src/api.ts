/** Host-only chat.voice.input contract. Discovery carries no transcript. */
export type VoiceInputRequest = { chatId: string; id?: string; phrase?: string };

/** A recording is pinned to one live invocation, even across repeated calls in the same chat. */
export type VoiceInputResult = { id: string | null } | { accepted: boolean };
