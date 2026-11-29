/** Compacts carriage-return progress for model output while preserving newline-delimited logs. */
export class TerminalProgress {
    private line = "";
    private carriageReturn = false;
    private refreshing = false;
    private published = "";
    private nextUpdateAt = 0;

    /** Consumes arbitrary stream boundaries and emits progress at most once every five seconds. */
    write(chunk: string, now: number): string {
        let output = "";
        for (const character of chunk) {
            if (this.carriageReturn) {
                this.carriageReturn = false;
                if (character === "\n") {
                    output += this.refreshing ? this.snapshot(true, now) : this.line + "\r\n";
                    this.resetLine();
                    continue;
                }
                this.refreshing = true;
                output += this.snapshot(false, now);
                this.line = "";
            }
            if (character === "\r") {
                this.carriageReturn = true;
            } else if (character === "\n") {
                output += this.refreshing ? this.snapshot(true, now) : this.line + "\n";
                this.resetLine();
            } else {
                this.line += character;
            }
        }
        if (!this.carriageReturn) {
            if (this.refreshing) {
                output += this.snapshot(false, now);
            } else {
                output += this.line;
                this.line = "";
            }
        }
        return output;
    }

    /** Flushes the latest partial line on completion or failure, even inside the throttle interval. */
    finish(): string {
        const output = this.refreshing ? this.snapshot(true, 0) : this.line + (this.carriageReturn ? "\r" : "");
        this.resetLine();
        return output;
    }

    /** Publishes the newest progress once without replaying identical snapshots. */
    private snapshot(force: boolean, now: number): string {
        if (!this.line || this.line === this.published || (!force && now < this.nextUpdateAt)) return "";
        this.published = this.line;
        this.nextUpdateAt = now + 5000;
        return this.line + "\n";
    }

    /** Starts a fresh logical line after a real newline or a final flush. */
    private resetLine(): void {
        this.line = "";
        this.carriageReturn = false;
        this.refreshing = false;
        this.published = "";
        this.nextUpdateAt = 0;
    }
}
