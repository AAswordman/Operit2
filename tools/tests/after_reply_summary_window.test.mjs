import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';

const path = 'core/crates/runtime/application/src/services/core/MessageCoordinationDelegate.rs';
const source = readFileSync(new URL(`../../${path}`, import.meta.url), 'utf8');
const afterReply = source.split('pub(crate) async fn checkSummaryAfterReply(')[1]
  .split('\n    fn launchSummary(')[0];

test('single-participant after-reply scheduling uses the persisted chat window', () => {
  assert.match(afterReply, /let window = if configuration\.participants\.len\(\) == 1 \{(?:(?!refreshStableContextWindow)[\s\S])*?loadChatHistory\(chatId\.clone\(\)\)[\s\S]*?\.currentWindowSize\s*\} else \{/);
  assert.match(afterReply, /shouldGenerateSummary\(\s*window, settings\.context\.maxContextTokens,\s*settings\.summary\.tokenThresholdRatio\(\), settings\.summary\.enableSummary,/);
  assert.match(afterReply, /current_tokens: window,[\s\S]*?trigger_point: SummaryTriggerPoint::AfterReply/);
});

test('after-reply keeps group estimation and the pre-execution threshold recheck', () => {
  assert.match(afterReply, /\} else \{\s*self\.refreshStableContextWindow\(\s*service, Some\(chatId\.clone\(\)\), None,/);
  assert.match(afterReply, /for participant in &configuration\.participants/);
  assert.match(afterReply, /autoContinue: false/);
  const execution = source.split('async fn generateAndStoreSummary(')[1].split('let insertPosition')[0];
  assert.match(execution, /if let Some\(trigger\) = request\.trigger\.as_mut\(\)[\s\S]*?summaryHistoryForExecution[\s\S]*?shouldGenerateSummary/);
});