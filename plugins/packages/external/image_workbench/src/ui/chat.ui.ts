import type { ComposeDslContext, ComposeNode } from '../../../../../types/v200/compose-dsl';
import { text } from '../lang';
import { useJob } from './job';
import { useEditor } from './editor';
import { previews, useProgress } from './preview';

/** Observes a tool invocation without starting or replaying a paid operation on mount. */
export default function ChatImage(ctx: ComposeDslContext): ComposeNode {
  const { UI } = ctx;
  const [chatId] = ctx.useState('chatId', '');
  const [id] = ctx.useState('taskId', '');
  const task = useJob(ctx, id), record = task.result, error = task.error;
  const editor = useEditor(ctx, { chatId });
  const children = useProgress(ctx, task.pending && !error ? task.job : null);
  if (error) children.push(UI.Text({ text: error, color: 'error' }), UI.TextButton({ text: text('refresh'), onClick: task.refresh }));
  else if (!task.pending && !record) children.push(UI.LinearProgressIndicator({ fillMaxWidth: true }));
  else if (record && task.job) children.push(...previews(ctx, record, editor.open, task.job.ratio));
  return UI.Column({ fillMaxWidth: true, spacing: 6, horizontalAlignment: 'start' }, [...children, ...editor.dialog()]);
}
