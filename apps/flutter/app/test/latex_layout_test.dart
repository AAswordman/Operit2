import 'package:flutter/material.dart';
import 'package:flutter_math_fork/ast.dart';
import 'package:flutter_math_fork/flutter_math.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/common/markdown/MarkdownLatexBlock.dart';

const _matchCard = r'''
\begin{array}{l}
\hspace{-2pt}
\fcolorbox{#1A1A1A}{#1A1A1A}{
  \begin{array}{l}
  \hspace{16pt} \\
  \textcolor{#4DA6FF}{\textbf{蓝方 (YG)}}
  \hspace{90pt} \textcolor{#FF4D4D}{\textbf{红方 (KZ)}} \\
  \hspace{16pt} \textcolor{#333333}{\textsf{\rule{250pt}{0.8pt}}} \\
  \hspace{16pt} \textcolor{#FFFFFF}{\textsf{对抗路：吕布}}
  \hspace{58pt} \textcolor{#FFFFFF}{\textsf{对抗路：狂铁}} \\
  \hspace{16pt} \textcolor{#FFFFFF}{\textsf{打野：镜}}
  \hspace{74pt} \textcolor{#FFFFFF}{\textsf{打野：澜}} \\
  \textcolor{#FFFFFF}{\textsf{深色模式 · 精修展示}}
  \end{array}
}
\end{array}
''';

/// Verifies text and math mode transitions used by colored LaTeX layouts.
void main() {
  test('middle dots parse in math and styled text', () {
    for (final source in [
      'a · b',
      r'\text{深色模式 · 精修展示}',
      r'\textbf{A \cdotp B}',
      r'\textcolor{#FFFFFF}{\textsf{蓝方 · 红方}}',
    ]) {
      final formula = Math.tex(source);
      expect(formula.parseError, isNull, reason: source);
      expect(
        _descendants(
          formula.ast!.greenRoot,
        ).whereType<SymbolNode>().where((node) => node.symbol == '⋅'),
        hasLength(1),
      );
    }
  });

  test('math environments restore the enclosing text mode and spaces', () {
    for (final environment in [
      r'\begin{array}{l}x^2 \\ y\end{array}',
      r'\begin{matrix}x^2 & y\end{matrix}',
      r'\begin{aligned}x &= y^2\end{aligned}',
    ]) {
      final formula = Math.tex(r'\text{A ' + environment + r' B C}');
      expect(formula.parseError, isNull, reason: environment);
      final symbols = _descendants(
        formula.ast!.greenRoot,
      ).whereType<SymbolNode>().toList();
      expect(symbols.singleWhere((node) => node.symbol == 'x').mode, Mode.math);
      expect(symbols.singleWhere((node) => node.symbol == 'B').mode, Mode.text);
      expect(symbols.singleWhere((node) => node.symbol == 'C').mode, Mode.text);
      expect(symbols.where((node) => node.symbol == ' '), hasLength(3));
    }
  });

  test('rules retain dimensions, shift and color inside styled text', () {
    final formula = Math.tex(
      r'\textcolor{#333333}{\textsf{\rule[2pt]{250pt}{0.8pt}}}',
    );
    expect(formula.parseError, isNull);
    final nodes = _descendants(formula.ast!.greenRoot).toList();
    final rule = nodes.whereType<SpaceNode>().single;
    expect(rule.width.value, 250);
    expect(rule.width.unit, Unit.pt);
    expect(rule.height.value, 0.8);
    expect(rule.height.unit, Unit.pt);
    expect(rule.shift.value, 2);
    expect(rule.shift.unit, Unit.pt);
    expect(rule.fill, isTrue);
    expect(rule.mode, Mode.text);
    expect(
      nodes.whereType<StyleNode>().map((node) => node.optionsDiff.color),
      contains(const Color(0xFF333333)),
    );
  });

  test('nested match card retains arrays, borders and text colors', () {
    final formula = Math.tex(_matchCard);
    expect(formula.parseError, isNull);
    final nodes = _descendants(formula.ast!.greenRoot).toList();
    expect(nodes.whereType<MatrixNode>(), hasLength(2));
    final box = nodes.whereType<EnclosureNode>().single;
    expect(box.hasBorder, isTrue);
    expect(box.bordercolor, const Color(0xFF1A1A1A));
    expect(box.backgroundcolor, const Color(0xFF1A1A1A));
    expect(
      nodes.whereType<StyleNode>().map((node) => node.optionsDiff.color),
      containsAll([
        const Color(0xFF4DA6FF),
        const Color(0xFFFF4D4D),
        const Color(0xFF333333),
        const Color(0xFFFFFFFF),
      ]),
    );
  });

  test('invalid environments still report their original errors', () {
    final cases = {
      r'\text{\begin{unknown}x\end{unknown}}': 'No such environment',
      r'\text{\begin{array}{l}x\end{matrix}}': 'Mismatch',
      r'\text{\begin{array}{z}x\end{array}}': 'Unknown column alignment',
    };
    for (final entry in cases.entries) {
      expect(
        Math.tex(entry.key).parseError?.message,
        contains(entry.value),
        reason: entry.key,
      );
    }
  });

  testWidgets('Markdown renders the nested card in a narrow chat', (
    tester,
  ) async {
    await tester.pumpWidget(
      const MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 320,
            child: MarkdownLatexBlock(
              content: r'$$' + _matchCard + r'$$',
              textColor: Colors.black,
            ),
          ),
        ),
      ),
    );
    expect(tester.widget<Math>(find.byType(Math)).parseError, isNull);
    expect(tester.takeException(), isNull);
    expect(
      tester
          .widget<SingleChildScrollView>(find.byType(SingleChildScrollView))
          .scrollDirection,
      Axis.horizontal,
    );
    expect(
      tester.widgetList<Container>(find.byType(Container)).any((widget) {
        final decoration = widget.decoration;
        return decoration is BoxDecoration &&
            decoration.color == const Color(0xFF1A1A1A) &&
            decoration.border?.top.color == const Color(0xFF1A1A1A);
      }),
      isTrue,
    );
  });

  testWidgets('invalid inline math displays its complete source', (
    tester,
  ) async {
    const source = r'$\unknownCommand$';
    await tester.pumpWidget(
      const MaterialApp(
        home: Scaffold(
          body: MarkdownInlineLatex(content: source, textColor: Colors.black),
        ),
      ),
    );

    expect(find.text(source), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('inline math wraps at its TeX break points', (tester) async {
    await tester.pumpWidget(
      const MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 72,
            child: MarkdownInlineLatex(
              content: r'$x+x+x+x+x+x+x+x+x+x+x+x$',
              textColor: Colors.black,
            ),
          ),
        ),
      ),
    );

    final wrap = find.byType(Wrap);
    final parts = find.descendant(of: wrap, matching: find.byType(Math));
    expect(parts, findsWidgets);
    expect(tester.getSize(wrap).width, lessThanOrEqualTo(72));
    expect(
      tester.getSize(wrap).height,
      greaterThan(tester.getSize(parts.first).height),
    );
    expect(tester.takeException(), isNull);
  });
}

/// Walks the parsed tree to inspect the semantics beneath layout wrappers.
Iterable<GreenNode> _descendants(GreenNode node) sync* {
  yield node;
  for (final child in node.children.whereType<GreenNode>()) {
    yield* _descendants(child);
  }
}
