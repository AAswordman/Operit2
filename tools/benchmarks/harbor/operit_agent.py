"""Run the packaged Operit2 CLI inside a Harbor task sandbox."""

import asyncio
import json
import shlex
import tempfile
from pathlib import Path

from harbor.agents.base import BaseAgent
from harbor.environments.base import BaseEnvironment
from harbor.models.agent.context import AgentContext


class OperitAgent(BaseAgent):
    """Adapt the public CLI without replacing its prompts, tools, or agent loop."""

    # Resolve host artifacts before the sandbox starts.
    def __init__(self, logs_dir, model_name=None, *, bundle_path, providers_path,
                 provider_id="DEEPSEEK", thinking="high", **kwargs):
        kwargs.pop("skip_model_parsing", None)
        super().__init__(logs_dir, model_name, skip_model_parsing=True, **kwargs)
        self.bundle = Path(bundle_path).resolve(strict=True)
        self.providers = Path(providers_path).resolve(strict=True)
        self.provider_id = provider_id
        self.thinking = thinking
        self.chat_id = None
        self.cli_version = None
        self.cli_env = {
            "OPERIT_CLI_CONFIG_DIR": "/opt/operit-state/config",
            "OPERIT_CLI_SECRET_STORE": "file",
            "DBUS_SYSTEM_BUS_ADDRESS": "unix:path=/opt/operit-state/system-bus",
            "DBUS_SESSION_BUS_ADDRESS": "unix:path=/opt/operit-state/session-bus",
        }

    # Identify the adapter in Harbor results.
    @staticmethod
    def name():
        return "operit2"

    # Report the installed CLI version once the sandbox is ready.
    def version(self):
        return self.cli_version

    # Execute one CLI command and retain only its credential-free response.
    async def cli(self, environment, *args):
        result = await environment.exec(
            command=shlex.join(["/opt/operit/operit2", "cli", *args, "--json"]),
            env=self.cli_env,
            timeout_sec=180,
        )
        if result.return_code:
            raise RuntimeError(f"Operit2 {args[0]} {args[1:2]} failed: {result.stdout} {result.stderr}")
        return json.loads(result.stdout)

    # Install the local bundle and configure a fresh, isolated task identity.
    async def setup(self, environment: BaseEnvironment):
        result = await environment.exec(command="mkdir -p /opt/operit /opt/operit-state/config")
        if result.return_code:
            raise RuntimeError(result.stderr)
        await environment.upload_file(self.bundle, "/opt/operit-bundle.tar.gz")
        await environment.upload_file(self.providers, "/opt/operit-providers.json")
        result = await environment.exec(command="tar -xzf /opt/operit-bundle.tar.gz -C /opt/operit")
        if result.return_code:
            raise RuntimeError(result.stderr)
        daemon = "/opt/operit/lib/ld-linux-x86-64.so.2 --library-path /opt/operit/lib /opt/operit/dbus-daemon"
        for bus in ("system-bus", "session-bus"):
            result = await environment.exec(
                command=daemon + " --config-file=/opt/operit/dbus.conf --fork --nopidfile "
                + "--address=unix:path=/opt/operit-state/" + bus,
            )
            if result.return_code:
                raise RuntimeError(f"Private D-Bus startup failed: {result.stderr}")
        storage = {
            "runtimeRoot": "/opt/operit-state/runtime",
            "workspaceRoot": "/opt/operit-state/workspaces",
            "activeIdentityId": "benchmark",
            "identities": [{"id": "benchmark", "name": "Harbor benchmark", "createdAt": 1}],
        }
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "storage.json"
            path.write_text(json.dumps(storage))
            await environment.upload_file(path, "/opt/operit-state/config/storage.json")
        await self.cli(environment, "model", "providers-import", "@/virtual/linux/opt/operit-providers.json")
        result = await environment.exec(command="rm -f /opt/operit-providers.json /opt/operit-bundle.tar.gz")
        if result.return_code:
            raise RuntimeError(result.stderr)
        await self.cli(environment, "approval", "full")
        await self.cli(environment, "model", "function-set", "CHAT", self.provider_id, self.model_name)
        await self.cli(environment, "model", "function-follow-chat")
        await self.cli(environment, "model", "thinking", self.provider_id, self.model_name, self.thinking)
        workspace = await self.cli(environment, "workspace", "create", "Harbor task", "--native", "/app")
        chat = await self.cli(environment, "chat", "new")
        self.chat_id = chat["chatId"]
        binding = await self.cli(environment, "workspace", "bind", self.chat_id, workspace["workspaceId"])
        self.cli_version = (await self.cli(environment, "version"))["cliVersion"]
        self.logs_dir.mkdir(parents=True, exist_ok=True)
        (self.logs_dir / "workspace.json").write_text(json.dumps(workspace | {"binding": binding}, indent=2))
        coding_package = "com.operit.coding_suite"
        await self.cli(environment, "package", "enable", coding_package)
        packages = await self.cli(environment, "package", "list")
        coding = next(package for package in packages if package["name"] == coding_package)
        if not coding["enabled"]:
            raise RuntimeError("Coding Suite is disabled in this trial")
        (self.logs_dir / "coding-suite.json").write_text(json.dumps(coding, ensure_ascii=False, indent=2))
        model = await self.cli(environment, "model", "show", self.provider_id, self.model_name)
        (self.logs_dir / "model.json").write_text(json.dumps(model, ensure_ascii=False, indent=2))

    # Save the native transcript while the task environment is still available.
    async def save_transcript(self, environment, context, *, agent_finished):
        try:
            async with asyncio.timeout(20):
                history = await self.cli(environment, "chat", "show", self.chat_id)
            (self.logs_dir / "chat.json").write_text(
                json.dumps(history, ensure_ascii=False, indent=2), encoding="utf-8"
            )
        except Exception as error:
            (self.logs_dir / "transcript-error.txt").write_text(
                f"{type(error).__name__}: {error}\n", encoding="utf-8"
            )
            if agent_finished:
                raise
        else:
            context.metadata["native_transcript"] = "chat.json"

    # Submit once and retain diagnostics before Harbor tears down the sandbox.
    async def run(self, instruction: str, environment: BaseEnvironment, context: AgentContext):
        context.metadata = {"chat_id": self.chat_id, "thinking": self.thinking}
        instruction_path = self.logs_dir / "instruction.txt"
        instruction_path.write_text(instruction, encoding="utf-8")
        command = shlex.join(["/opt/operit/operit2", "cli", "chat", "send", "--chat", self.chat_id])
        agent_finished = False
        try:
            await environment.upload_file(instruction_path, "/opt/operit-state/instruction.txt")
            result = await environment.exec(
                command=command + ' "$(cat /opt/operit-state/instruction.txt)" --json'
                ' 2>&1 > /logs/agent/receipt.json'
                ' | LC_ALL=C sed -u -E \'/^[{]"type":"chat_(snapshot|delta)",/d\' > /logs/agent/stderr.txt;'
                ' status=${PIPESTATUS[0]};'
                ' cat /logs/agent/receipt.json; exit "$status"',
                env=self.cli_env,
            )
            context.metadata["return_code"] = result.return_code
            if result.return_code:
                raise RuntimeError(f"Operit2 task exited with {result.return_code}; see agent/stderr.txt")
            receipt = json.loads(result.stdout)
            context.metadata["outcome"] = receipt.get("outcome")
            agent_finished = True
        finally:
            await self.save_transcript(environment, context, agent_finished=agent_finished)
