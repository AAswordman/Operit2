import 'package:flutter/material.dart';
import 'package:flutter_math_fork/ast.dart';
import 'package:flutter_math_fork/flutter_math.dart';
import 'package:flutter_math_fork/src/ast/nodes/enclosure.dart'
    show LinePainter;
import 'package:flutter_math_fork/src/encoder/tex/encoder.dart';
import 'package:flutter_math_fork/src/render/layout/reset_dimension.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/common/markdown/MarkdownLatexBlock.dart';

const _formulas = <String, String>{
  'fractions and radicals': r'\frac{a}{b}+\dfrac{x^2}{\sqrt[3]{y}}+\tfrac12',
  'continued fractions and binomials': r'\cfrac{1}{1+\frac{1}{x}}+\binom{n}{k}',
  'infix fractions': r'{a\over b}+{n\choose k}+{a\atop b}',
  'general fractions': r'\genfrac{[}{]}{1pt}{0}{a}{b}',
  'integrals and sums': r'\int_0^1 x\,dx+\sum_{i=1}^{n}i+\prod_{i=1}^n i',
  'limits and operators':
      r'\lim_{x\to0}\frac{\sin x}{x}+\operatorname*{arg\,max}_{x}f(x)',
  'scripts and braces': r'x_i^2+\underbrace{a+b}_{n}+\overbrace{c+d}^{m}',
  'accents and arrows':
      r'\hat{x}+\widetilde{AB}+\overline{AB}+\underline{x}+\vec{v}+\xrightarrow[below]{above}',
  'delimiters': r'\left\langle\frac{x}{y}\middle|z\right\rangle+\Bigl[ x\Bigr]',
  'math fonts':
      r'\mathnormal{x}+\mathbb{R}+\mathcal{F}+\mathscr{L}+\mathfrak{g}+\bm{\alpha}',
  'text styles':
      r'\textbf{粗体}\textit{斜体}\textsf{无衬线}\texttt{code}\textnormal{正文}',
  'text boxes':
      r'\mbox{中文 · English $x^2$}\hbox{A B}\text{C \ensuremath{\frac12} D}',
  'text symbols':
      r'\text{A\textbullet B\textperiodcentered C\textellipsis D\%\_\&\#\$}',
  'sizes': r'{\tiny x}{\small x}{\large x}{\Huge x}{\scriptstyle x}',
  'color forms':
      r'\textcolor{red}{a}+\textcolor{#abc}{b}+\textcolor{AABBCC}{c}',
  'color declarations': r'{\color{blue}x+y}+\text{\color{red}A B}',
  'color boxes': r'\colorbox{yellow}{A B}\fcolorbox{blue}{#abc}{\textbf{中文}}',
  'boxed math': r'\boxed{\frac{x}{y}}+\fbox{A $x^2$ B}',
  'strikeouts': r'\cancel{x}+\bcancel{y}+\xcancel{z}+\text{\sout{删除}}',
  'spacing': r'a\,b\:c\;d\!e\quad f\qquad g\hspace*{2pt}h\hspace{-2pt}i',
  'phantoms':
      r'\phantom{x}+\hphantom{x}+\vphantom{\frac{x}{y}}+\mathstrut+\strut',
  'smash': r'a\smash{\frac{x}{y}}b+\smash[t]{x}+\smash[b]{y}',
  'lap boxes':
      r'\mathllap{a}b+\mathrlap{x}y+\mathclap{z}w+\llap{A}B+\rlap{C}D+\clap{E}F',
  'raise boxes': r'\raisebox{2pt}{上移}+\raisebox{-2pt}{下移}',
  'newlines': r'a+b\\[4pt]c+d\newline e+f',
  'styled newlines': r'\textcolor{blue}{\textsf{第一行\\*[2pt]第二行}}',
  'array rules':
      r'\begin{array}{|l:r|}\hline a&b\\[2pt]\hdashline c&d\\\hline\end{array}',
  'matrix': r'\begin{matrix}a&b\\c&d\end{matrix}',
  'pmatrix': r'\begin{pmatrix}a&b\\c&d\end{pmatrix}',
  'bmatrix': r'\begin{bmatrix}a&b\\c&d\end{bmatrix}',
  'Bmatrix': r'\begin{Bmatrix}a&b\\c&d\end{Bmatrix}',
  'vmatrix': r'\begin{vmatrix}a&b\\c&d\end{vmatrix}',
  'Vmatrix': r'\begin{Vmatrix}a&b\\c&d\end{Vmatrix}',
  'small matrix': r'\begin{smallmatrix}a&b\\c&d\end{smallmatrix}',
  'starred matrix': r'\begin{bmatrix*}[r]a&bbb\\ccc&d\end{bmatrix*}',
  'substack': r'\sum_{\substack{0<i<n\\i\ne j}}i',
  'cases': r'f(x)=\begin{cases}x^2&x>0\\0&x\le0\end{cases}',
  'right display cases': r'\begin{drcases}a&b\\c&d\end{drcases}',
  'aligned': r'\begin{aligned}x&=a+b\\y&=c+d\\\end{aligned}',
  'align': r'\begin{align}x&=a\\y&=b\end{align}',
  'align star': r'\begin{align*}x&=a\\y&=b\end{align*}',
  'split': r'\begin{split}x&=a\\&=b\end{split}',
  'alignedat': r'\begin{alignedat}{2}x&=a&y&=b\\z&=c&w&=d\end{alignedat}',
  'alignat': r'\begin{alignat*}{1}x&=a\\y&=b\end{alignat*}',
  'gathered': r'\begin{gathered}a+b\\c+d\end{gathered}',
  'gather': r'\begin{gather}a+b\\c+d\end{gather}',
  'gather star': r'\begin{gather*}a+b\\c+d\end{gather*}',
  'equation': r'\begin{equation}E=mc^2\end{equation}',
  'equation star': r'\begin{equation*}\frac{x}{y}\end{equation*}',
  'explicit tags': r'\begin{equation}E=mc^2\tag{1}\end{equation}',
  'literal tags': r'x+y=z\tag*{结果}',
  'nested layouts':
      r'\fcolorbox{black}{#eee}{\begin{gathered}\textbf{标题 · 测试}\\\colorbox{yellow}{\ensuremath{\begin{pmatrix}a&b\\c&d\end{pmatrix}}}\end{gathered}}',
  'newcommand defaults':
      r'\newcommand{\pair}[2][x]{(#1,#2)}\pair{y}+\pair[z]{w}',
  'local definitions': r'\def\unit{a}{\def\unit{b}\unit}\unit',
  'functions at row boundaries':
      r'\sum_i\\\sin\newline\begin{array}{c}\cos\\\max\end{array}',
  'functions at alignment boundaries':
      r'\begin{aligned}\sin&=\cos\\\max&=\min\end{aligned}',
  'single-token boxes': r'\fbox X+\raisebox{2pt}Y+\llap Z+\smash W',
};

/// Checks parsing, actual layout, drawing, and semantics across common LaTeX.
void main() {
  for (final entry in _formulas.entries) {
    testWidgets('renders ${entry.key}', (tester) async {
      final formula = Math.tex(entry.value);
      expect(formula.parseError?.message, isNull, reason: entry.value);
      await tester.pumpWidget(_surface(entry.value));
      expect(tester.takeException(), isNull, reason: entry.value);
      final mathSize = tester.getSize(find.byType(Math));
      expect(mathSize.width.isFinite && mathSize.height.isFinite, isTrue);
    });
  }

  testWidgets('borderless color boxes paint their background', (tester) async {
    await tester.pumpWidget(_surface(r'\colorbox{#123456}{A B}'));
    final decorations = tester
        .widgetList<Container>(find.byType(Container))
        .map((widget) => widget.decoration)
        .whereType<BoxDecoration>();
    final box = decorations.singleWhere(
      (box) => box.color == const Color(0xFF123456),
    );
    expect(box.border, isNull);
  });

  for (final entry in {
    r'\cancel{x}': 1,
    r'\bcancel{x}': 1,
    r'\xcancel{x}': 2,
  }.entries) {
    testWidgets('${entry.key} paints all diagonal strokes', (tester) async {
      await tester.pumpWidget(_surface(entry.key));
      final painters = tester
          .widgetList<CustomPaint>(find.byType(CustomPaint))
          .map((widget) => widget.painter)
          .whereType<LinePainter>()
          .toList();
      expect(painters, hasLength(entry.value));
      if (entry.key != r'\cancel{x}') {
        expect(
          painters.any(
            (painter) =>
                painter.startRelativeY == 0 && painter.endRelativeY == 1,
          ),
          isTrue,
        );
      }
    });
  }

  testWidgets('negative spacing moves the following symbol left', (
    tester,
  ) async {
    await tester.pumpWidget(_surface(r'a\hspace{0pt}b'));
    final normal = _symbolPosition(tester, 'b');
    await tester.pumpWidget(_surface(r'a\hspace{-2pt}b'));
    final shifted = _symbolPosition(tester, 'b');
    final delta = 2.0.pt.toLpUnder(MathOptions(fontSize: 14));
    expect(normal.dx - shifted.dx, closeTo(delta, 0.01));
    expect(normal.dy, closeTo(shifted.dy, 0.01));
  });

  testWidgets('newlines create separate rows and retain gaps', (tester) async {
    await tester.pumpWidget(_surface(r'a\\[5pt]b'));
    expect(
      _symbolPosition(tester, 'b').dy,
      greaterThan(_symbolPosition(tester, 'a').dy),
    );
    final formula = tester.widget<Math>(find.byType(Math));
    final rows = _nodes(
      formula.ast!.greenRoot,
    ).whereType<EquationArrayNode>().single;
    expect(rows.body, hasLength(2));
    expect(rows.rowSpacings.first.value, 5);
    expect(rows.rowSpacings.first.unit, Unit.pt);
  });

  test('aligned trailing row separators do not add a blank row', () {
    final formula = Math.tex(r'\begin{aligned}a&=b\\\end{aligned}');
    expect(formula.parseError?.message, isNull);
    expect(
      _nodes(formula.ast!.greenRoot).whereType<EquationArrayNode>().single.body,
      hasLength(1),
    );
  });

  test('starred matrix alignment is applied to every column', () {
    final formula = Math.tex(r'\begin{matrix*}[l]a&b\\c&d\end{matrix*}');
    expect(formula.parseError?.message, isNull);
    expect(
      _nodes(
        formula.ast!.greenRoot,
      ).whereType<MatrixNode>().single.columnAligns,
      [MatrixColumnAlign.left, MatrixColumnAlign.left],
    );
  });

  testWidgets(
    'smash and lap keep contents visible with the requested dimensions',
    (tester) async {
      await tester.pumpWidget(_surface(r'\smash[t]{x}\mathllap{y}z'));
      final boxes = tester
          .widgetList<ResetDimension>(find.byType(ResetDimension))
          .toList();
      expect(boxes.any((box) => box.height == 0 && box.depth == null), isTrue);
      expect(
        boxes.any(
          (box) =>
              box.width == 0 &&
              box.horizontalAlignment == CrossAxisAlignment.end,
        ),
        isTrue,
      );
      expect(find.text('x', findRichText: true), findsOneWidget);
      expect(find.text('y', findRichText: true), findsOneWidget);
    },
  );

  test('dimension commands can be encoded and parsed again', () {
    for (final source in [
      r'\smash{x}',
      r'\smash[t]{x}',
      r'\smash[b]{x}',
      r'\mathllap{x}',
      r'\mathrlap{x}',
      r'\mathclap{x}',
      r'\smash{\textcolor{#123456}{x}}',
    ]) {
      final ast = Math.tex(source).ast!;
      final encoded = ast.greenRoot.encodeTeX();
      expect(Math.tex(encoded).parseError?.message, isNull, reason: encoded);
    }
  });

  test('custom macro arguments and definition scope retain TeX semantics', () {
    final cases = {
      r'\newcommand{\pair}[2][x]{(#1,#2)}\pair{y}\pair[z]{w}': r'(x,y)(z,w)',
      r'\newcommand*{\pair}[2][{a]b}]{#1+#2}\pair{c}': r'{a]b}+c',
      r'\newcommand{\unit}{a}\providecommand{\unit}{b}\unit': 'a',
      r'\def\unit{a}{\def\unit{b}\unit}\unit': r'{b}a',
      r'\def\pair#1/#2;{#1+#2}\pair a/b;': 'a+b',
    };
    for (final entry in cases.entries) {
      final formula = Math.tex(entry.key);
      expect(formula.parseError?.message, isNull, reason: entry.key);
      expect(
        formula.ast!.greenRoot.encodeTeX(),
        Math.tex(entry.value).ast!.greenRoot.encodeTeX(),
        reason: entry.key,
      );
    }
    expect(Math.tex(r'\unit').parseError, isNotNull);
  });

  test('explicit tags produce visible text and stay local to a formula', () {
    final formula = Math.tex(r'x\tag{42}');
    expect(formula.parseError?.message, isNull);
    final text = _nodes(
      formula.ast!.greenRoot,
    ).whereType<SymbolNode>().map((node) => node.symbol).join();
    expect(text, 'x(42)');
    expect(Math.tex(r'\df@tag').parseError, isNotNull);
  });

  testWidgets('single-token text boxes retain their visible contents', (
    tester,
  ) async {
    await tester.pumpWidget(_surface(r'\fbox X+\raisebox{2pt}Y+\llap Z'));
    for (final symbol in ['X', 'Y', 'Z']) {
      expect(find.text(symbol, findRichText: true), findsOneWidget);
    }
  });

  test('textnormal resets family, weight and shape inside styled text', () {
    final formula = Math.tex(r'\textbf{\textit{\textnormal{x}}}');
    expect(formula.parseError?.message, isNull);
    final styles = _nodes(
      formula.ast!.greenRoot,
    ).whereType<StyleNode>().toList();
    var options = MathOptions();
    for (final style in styles) {
      options = options.merge(style.optionsDiff);
    }
    expect(options.textFontOptions?.fontFamily, 'Main');
    expect(options.textFontOptions?.fontWeight, FontWeight.normal);
    expect(options.textFontOptions?.fontShape, FontStyle.normal);
  });

  test('malformed commands report parse errors without runtime exceptions', () {
    for (final source in [
      r'\newcommand{\x}[10]{#1}',
      r'\newcommand{\x}[1]{#2}',
      r'\newcommand{\x}[0][a]{b}',
      r'\newcommand{x}{b}',
      r'\newcommand{\x}[1][a]{#1}\x[',
      r'\smash[z]{x}',
      r'\begin{matrix*}[z]x\end{matrix*}',
      r'\begin{gathered}a&b\end{gathered}',
      r'\begin{equation}a\\b\end{equation}',
      r'a\cr b',
      r'x\tag{1}\tag{2}',
    ]) {
      final error = Math.tex(source).parseError;
      expect(error, isNotNull, reason: source);
      expect(error!.message, isNot(contains('Unsanitized')), reason: source);
    }
  });
}

/// Builds the same horizontally scrolling formula surface used by chat.
Widget _surface(String source) => MaterialApp(
  home: Scaffold(
    body: SizedBox(
      width: 320,
      child: MarkdownLatexBlock(content: source, textColor: Colors.black),
    ),
  ),
);

/// Locates a rendered symbol so spacing and row placement can be measured.
Offset _symbolPosition(WidgetTester tester, String symbol) =>
    tester.getTopLeft(find.text(symbol, findRichText: true));

/// Traverses AST wrappers to inspect layout semantics.
Iterable<GreenNode> _nodes(GreenNode node) sync* {
  yield node;
  for (final child in node.children.whereType<GreenNode>()) {
    yield* _nodes(child);
  }
}
