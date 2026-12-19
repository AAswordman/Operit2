import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';

/// Subscribes a UI region to the value it actually renders.
class ValueListenableSelector<T, S> extends StatefulWidget {
  /// Creates a local subscription to one projection of a source value.
  const ValueListenableSelector({
    super.key,
    required this.valueListenable,
    required this.select,
    required this.builder,
  });

  final ValueListenable<T> valueListenable;
  final S Function(T value) select;
  final Widget Function(BuildContext context, S value) builder;

  /// Owns the selected value and its source subscription.
  @override
  State<ValueListenableSelector<T, S>> createState() =>
      _ValueListenableSelectorState<T, S>();
}

class _ValueListenableSelectorState<T, S>
    extends State<ValueListenableSelector<T, S>> {
  late S _selected;

  /// Reads and subscribes before the first local build.
  @override
  void initState() {
    super.initState();
    _selected = widget.select(widget.valueListenable.value);
    widget.valueListenable.addListener(_onValue);
  }

  /// Rebinds replaced sources and applies the current projection configuration.
  @override
  void didUpdateWidget(covariant ValueListenableSelector<T, S> oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.valueListenable != widget.valueListenable) {
      oldWidget.valueListenable.removeListener(_onValue);
      widget.valueListenable.addListener(_onValue);
    }
    _selected = widget.select(widget.valueListenable.value);
  }

  /// Schedules this region only when its selected value changes.
  void _onValue() {
    final next = widget.select(widget.valueListenable.value);
    if (_selected == next) return;
    setState(() => _selected = next);
  }

  /// Releases the local subscription when its UI region leaves the tree.
  @override
  void dispose() {
    widget.valueListenable.removeListener(_onValue);
    super.dispose();
  }

  /// Builds the region with its latest selected value.
  @override
  Widget build(BuildContext context) => widget.builder(context, _selected);
}
