// ignore_for_file: file_names

import 'package:flutter/material.dart';

import 'package:operit2/l10n/AppLocalization.dart';
import '../../chat/components/style/bubble/BubbleSurface.dart';
import '../components/SettingsControlStyles.dart';

/// Repeat bounds enforced by the theme snapshot for both bubble axes.
const _bubbleRepeatStartMin = 0.05;
const _bubbleRepeatStartMax = 0.90;
const _bubbleRepeatEndMax = 0.95;

/// Keeps at least one percent of the cropped image between the cuts.
double _bubbleRepeatEndMin(double start) => start + 0.01;

/// Checks imported stretch markers against the same limits as the sliders.
(double, double) bubbleRepeatRangeFromMarkers(List<int> marked, int innerSize) {
  if (marked.isEmpty || innerSize <= 0) {
    throw StateError('nine-patch bubble image is missing stretch markers');
  }
  final start = marked.first / innerSize;
  final end = (marked.last + 1) / innerSize;
  final span = marked.last + 1 - marked.first;
  if (start < _bubbleRepeatStartMin ||
      start > _bubbleRepeatStartMax ||
      end > _bubbleRepeatEndMax ||
      span * 100 < innerSize) {
    throw const FormatException(
      'Nine-patch markers must start at 5-90%, end by 95%, and span at least 1%.',
    );
  }
  // An exact 1% pixel span can round just below start + 0.01 in doubles.
  return (start, end.clamp(_bubbleRepeatEndMin(start), _bubbleRepeatEndMax));
}

/// Shows the zoomable original and live bubble preview while editing.
class BubbleImageAdjustEditor extends StatefulWidget {
  /// Creates an editor with a pinned side-by-side comparison.
  const BubbleImageAdjustEditor({
    super.key,
    required this.initialStyle,
    required this.onChanged,
    required this.previewBuilder,
    required this.initialContentPadding,
    required this.onContentPaddingChanged,
  });

  final BubbleImageStyle initialStyle;
  final ValueChanged<BubbleImageStyle> onChanged;
  final Widget Function(BuildContext, BubbleImageStyle, EdgeInsets)
  previewBuilder;
  final EdgeInsets initialContentPadding;
  final ValueChanged<EdgeInsets> onContentPaddingChanged;

  /// Creates the editor's draft and image zoom state.
  @override
  State<BubbleImageAdjustEditor> createState() =>
      _BubbleImageAdjustEditorState();
}

class _BubbleImageAdjustEditorState extends State<BubbleImageAdjustEditor> {
  late BubbleImageStyle _style;
  late EdgeInsets _contentPadding;
  final _transform = TransformationController();

  /// Starts from the stored image slicing parameters.
  @override
  void initState() {
    super.initState();
    _style = widget.initialStyle;
    _contentPadding = widget.initialContentPadding;
  }

  /// Updates each text inset independently from the image slicing parameters.
  void _changeContentPadding({double? left, double? right}) {
    setState(() {
      _contentPadding = _contentPadding.copyWith(left: left, right: right);
    });
    widget.onContentPaddingChanged(_contentPadding);
  }

  /// Releases the original-image viewport controller.
  @override
  void dispose() {
    _transform.dispose();
    super.dispose();
  }

  /// Updates the draft without changing its image, render mode, or saved values.
  void _change({
    double? cropLeft,
    double? cropTop,
    double? cropRight,
    double? cropBottom,
    double? repeatStart,
    double? repeatEnd,
    double? repeatYStart,
    double? repeatYEnd,
    double? scale,
  }) {
    setState(() {
      final xStart = repeatStart ?? _style.repeatXStartRatio;
      final yStart = repeatYStart ?? _style.repeatYStartRatio;
      _style = BubbleImageStyle(
        imagePath: _style.imagePath,
        renderMode: _style.renderMode,
        cropLeftRatio: cropLeft ?? _style.cropLeftRatio,
        cropTopRatio: cropTop ?? _style.cropTopRatio,
        cropRightRatio: cropRight ?? _style.cropRightRatio,
        cropBottomRatio: cropBottom ?? _style.cropBottomRatio,
        repeatXStartRatio: xStart,
        repeatXEndRatio: (repeatEnd ?? _style.repeatXEndRatio).clamp(
          _bubbleRepeatEndMin(xStart),
          _bubbleRepeatEndMax,
        ),
        repeatYStartRatio: yStart,
        repeatYEndRatio: (repeatYEnd ?? _style.repeatYEndRatio).clamp(
          _bubbleRepeatEndMin(yStart),
          _bubbleRepeatEndMax,
        ),
        imageScale: scale ?? _style.imageScale,
      );
    });
    widget.onChanged(_style);
  }

  /// Builds a compact percentage control for one source-image boundary.
  Widget _slider(
    String label,
    double value,
    ValueChanged<double> onChanged, {
    double min = 0,
    double max = 0.45,
  }) {
    return SettingsSliderRow(
      compact: true,
      label: label,
      value: value,
      min: min,
      max: max,
      divisions: ((max - min) * 100).round().clamp(1, 100),
      valueText: '${(value * 100).round()}%',
      onChanged: onChanged,
    );
  }

  /// Pairs controls even on phones, with scrolling reserved for the control pane.
  Widget _controls(List<Widget> children, {String? hint}) {
    return ListView(
      padding: const EdgeInsets.fromLTRB(12, 8, 12, 12),
      children: <Widget>[
        for (var index = 0; index < children.length; index += 2)
          Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              Expanded(child: children[index]),
              const SizedBox(width: 12),
              Expanded(child: children[index + 1]),
            ],
          ),
        if (hint != null)
          Text(hint, style: Theme.of(context).textTheme.bodySmall),
      ],
    );
  }

  /// Builds the comparison with the original on the left and the draft on the right.
  Widget _comparison(BuildContext context, AppLocalizations l10n) {
    final theme = Theme.of(context);
    return Column(
      children: <Widget>[
        Row(
          children: <Widget>[
            Expanded(
              child: Padding(
                padding: const EdgeInsetsDirectional.only(start: 12),
                child: Row(
                  children: <Widget>[
                    Expanded(
                      child: Text(
                        l10n.settingsAppearanceBubbleImageSource,
                        style: theme.textTheme.titleSmall,
                      ),
                    ),
                    IconButton(
                      tooltip: l10n.settingsAppearanceBubbleImageFitSource,
                      onPressed: () => _transform.value = Matrix4.identity(),
                      icon: const Icon(Icons.fit_screen),
                    ),
                  ],
                ),
              ),
            ),
            Expanded(
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 12),
                child: Text(
                  l10n.settingsAppearanceBubbleImagePreview,
                  style: theme.textTheme.titleSmall,
                ),
              ),
            ),
          ],
        ),
        Expanded(
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: <Widget>[
              Expanded(
                child: ColoredBox(
                  color: theme.colorScheme.surfaceContainerHighest,
                  child: InteractiveViewer(
                    transformationController: _transform,
                    minScale: 1,
                    maxScale: 8,
                    child: SizedBox.expand(
                      child: BubbleSliceSourceGuide(imageStyle: _style),
                    ),
                  ),
                ),
              ),
              const VerticalDivider(width: 1),
              Expanded(
                child: Center(
                  child: SingleChildScrollView(
                    padding: const EdgeInsets.all(12),
                    child: widget.previewBuilder(
                      context,
                      _style,
                      _contentPadding,
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
      ],
    );
  }

  /// Keeps the comparison above the scrollable parameter tabs.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final controls = Column(
      children: <Widget>[
        TabBar(
          labelPadding: const EdgeInsets.symmetric(horizontal: 4),
          tabs: <Widget>[
            Tab(text: l10n.settingsAppearanceBubbleImageCrop),
            Tab(text: l10n.settingsAppearanceBubbleImageGrid),
            Tab(text: l10n.settingsAppearanceBubbleImageScale),
          ],
        ),
        Expanded(
          child: TabBarView(
            children: <Widget>[
              _controls(<Widget>[
                _slider(
                  l10n.settingsAppearanceBubbleImageCropLeft,
                  _style.cropLeftRatio,
                  (value) => _change(cropLeft: value),
                ),
                _slider(
                  l10n.settingsAppearanceBubbleImageCropRight,
                  _style.cropRightRatio,
                  (value) => _change(cropRight: value),
                ),
                _slider(
                  l10n.settingsAppearanceBubbleImageCropTop,
                  _style.cropTopRatio,
                  (value) => _change(cropTop: value),
                ),
                _slider(
                  l10n.settingsAppearanceBubbleImageCropBottom,
                  _style.cropBottomRatio,
                  (value) => _change(cropBottom: value),
                ),
              ], hint: l10n.settingsAppearanceBubbleImageSourceHint),
              _controls(<Widget>[
                _slider(
                  l10n.settingsAppearanceBubbleImageRepeatStart,
                  _style.repeatXStartRatio,
                  (value) => _change(repeatStart: value),
                  min: _bubbleRepeatStartMin,
                  max: _bubbleRepeatStartMax,
                ),
                _slider(
                  l10n.settingsAppearanceBubbleImageRepeatEnd,
                  _style.repeatXEndRatio,
                  (value) => _change(repeatEnd: value),
                  min: _bubbleRepeatEndMin(_style.repeatXStartRatio),
                  max: _bubbleRepeatEndMax,
                ),
                _slider(
                  l10n.settingsAppearanceBubbleImageRepeatYStart,
                  _style.repeatYStartRatio,
                  (value) => _change(repeatYStart: value),
                  min: _bubbleRepeatStartMin,
                  max: _bubbleRepeatStartMax,
                ),
                _slider(
                  l10n.settingsAppearanceBubbleImageRepeatYEnd,
                  _style.repeatYEndRatio,
                  (value) => _change(repeatYEnd: value),
                  min: _bubbleRepeatEndMin(_style.repeatYStartRatio),
                  max: _bubbleRepeatEndMax,
                ),
              ], hint: l10n.settingsAppearanceBubbleImageGridHint),
              ListView(
                padding: const EdgeInsets.all(12),
                children: <Widget>[
                  SettingsSliderRow(
                    compact: true,
                    label: l10n.settingsAppearanceBubbleImageScale,
                    value: _style.imageScale,
                    min: 0.2,
                    max: 3,
                    divisions: 28,
                    valueText: '${_style.imageScale.toStringAsFixed(1)}x',
                    onChanged: (value) => _change(scale: value),
                  ),
                  SettingsSliderRow(
                    compact: true,
                    label: l10n.settingsAppearanceBubbleContentPaddingLeft,
                    value: _contentPadding.left,
                    min: 0,
                    max: 128,
                    divisions: 128,
                    valueText: '${_contentPadding.left.round()} dp',
                    onChanged: (value) => _changeContentPadding(left: value),
                  ),
                  SettingsSliderRow(
                    compact: true,
                    label: l10n.settingsAppearanceBubbleContentPaddingRight,
                    value: _contentPadding.right,
                    min: 0,
                    max: 128,
                    divisions: 128,
                    valueText: '${_contentPadding.right.round()} dp',
                    onChanged: (value) => _changeContentPadding(right: value),
                  ),
                ],
              ),
            ],
          ),
        ),
      ],
    );
    return DefaultTabController(
      length: 3,
      child: LayoutBuilder(
        builder: (context, constraints) => Column(
          children: <Widget>[
            SizedBox(
              height: (constraints.maxHeight * 0.5).clamp(0.0, 320.0),
              child: _comparison(context, l10n),
            ),
            Expanded(child: controls),
          ],
        ),
      ),
    );
  }
}
