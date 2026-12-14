// ignore_for_file: file_names

import 'NavigationLayoutMetrics.dart';

/// Retains the chosen conversation sidebar width across navigation layouts.
class NavigationSidebarState {
  /// Creates in-memory sidebar state for one main screen lifetime.
  NavigationSidebarState({this.width = navigationSidebarDefaultWidth});

  double width;
}
