// ignore_for_file: file_names

import 'package:flutter/material.dart';

import '../components/SettingsSatinControls.dart';

/// Shares satin section styling across workspace and terminal settings.
class WorkspaceSettingsSection extends StatelessWidget {
  /// Creates a section with an optional icon, action, and introductory description.
  const WorkspaceSettingsSection({
    super.key,
    required this.title,
    this.icon,
    this.action,
    this.description,
    this.margin = const EdgeInsets.only(bottom: 10),
    required this.children,
  });

  final String title;
  final IconData? icon;
  final Widget? action;
  final String? description;
  final EdgeInsetsGeometry margin;
  final List<Widget> children;

  /// Lays out the title, optional header action, description, and controls on one satin surface.
  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    return SatinSectionCard(
      icon: icon,
      title: title,
      action: action,
      margin: margin,
      children: [
        if (description != null)
          Padding(
            padding: const EdgeInsets.only(bottom: 10),
            child: Text(
              description!,
              style: TextStyle(
                fontSize: 12,
                height: 1.42,
                color: colors.onSurfaceVariant.withValues(alpha: 0.84),
              ),
            ),
          ),
        ...children,
      ],
    );
  }
}
