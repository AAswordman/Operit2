import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/common/ModelDisplayName.dart';

void main() {
  test('keeps GPT uppercase in fallback model labels', () {
    expect(modelDisplayName('gpt-4o-mini'), 'GPT 4o Mini');
    expect(modelDisplayName('openai/Gpt-5-2-codex'), 'GPT 5.2 Codex');
  });

  test('does not uppercase GPT inside a longer word', () {
    expect(modelDisplayName('gpt4all-j'), 'Gpt4all J');
  });

  test('preserves an explicit provider display name', () {
    expect(
      modelDisplayName('gpt-4o', listedName: 'Gpt custom label'),
      'Gpt custom label',
    );
  });
}
