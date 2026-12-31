import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/proxy/ToolArguments.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';

ToolCallArguments _args(ToolArgumentValue value) =>
    ToolCallArguments(values: {'item': value});

void main() {
  test(
    'equivalent nested typed arguments are equal without identity sharing',
    () {
      ToolCallArguments build({bool reverse = false}) {
        final entries = <String, ToolArgumentValue>{
          'items': ToolArgumentValue.array(
            items: [
              ToolArgumentValue.nullValue(),
              ToolArgumentValue.boolean(enabled: true),
              ToolArgumentValue.number(number: 1.0),
              ToolArgumentValue.string(text: 'a'),
            ],
          ),
          'flag': ToolArgumentValue.boolean(enabled: false),
        };
        return _args(
          ToolArgumentValue.object(
            fields: ToolCallArguments(
              values: reverse
                  ? Map.fromEntries(entries.entries.toList().reversed)
                  : entries,
            ),
          ),
        );
      }

      final first = build();
      expect(sameToolCallArgumentsForDisplay(first, first), isTrue);
      expect(
        sameToolCallArgumentsForDisplay(first, build(reverse: true)),
        isTrue,
      );
      expect(sameToolCallArgumentsForDisplay(null, null), isTrue);
      expect(
        sameToolCallArgumentsForDisplay(
          null,
          const ToolCallArguments(values: {}),
        ),
        isFalse,
      );
    },
  );

  test(
    'distinguishes type, numeric display, array order and nested shape changes',
    () {
      final cases = <(ToolArgumentValue, ToolArgumentValue)>[
        (
          ToolArgumentValue.string(text: '1'),
          ToolArgumentValue.number(number: 1),
        ),
        (
          ToolArgumentValue.number(number: 1),
          ToolArgumentValue.number(number: 1.0),
        ),
        (
          ToolArgumentValue.number(number: 0.0),
          ToolArgumentValue.number(number: -0.0),
        ),
        (
          ToolArgumentValue.boolean(enabled: false),
          ToolArgumentValue.boolean(enabled: true),
        ),
        (
          ToolArgumentValue.array(
            items: [
              ToolArgumentValue.string(text: 'a'),
              ToolArgumentValue.string(text: 'b'),
            ],
          ),
          ToolArgumentValue.array(
            items: [
              ToolArgumentValue.string(text: 'b'),
              ToolArgumentValue.string(text: 'a'),
            ],
          ),
        ),
        (
          ToolArgumentValue.array(items: [ToolArgumentValue.nullValue()]),
          ToolArgumentValue.array(items: []),
        ),
        (
          ToolArgumentValue.object(
            fields: _args(ToolArgumentValue.nullValue()),
          ),
          ToolArgumentValue.object(
            fields: _args(ToolArgumentValue.string(text: '')),
          ),
        ),
      ];
      for (final (left, right) in cases) {
        expect(
          sameToolCallArgumentsForDisplay(_args(left), _args(right)),
          isFalse,
        );
        expect(
          sameToolCallArgumentsForDisplay(_args(right), _args(left)),
          isFalse,
        );
      }
    },
  );
}
