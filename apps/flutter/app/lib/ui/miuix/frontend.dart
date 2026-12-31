import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_miuix/miuix.dart';
import '../../l10n/AppLocalization.dart';
import '../features/chat/viewmodel/ChatViewModel.dart';
import '../features/onboarding/OnboardingAgreement.dart';
import 'controls.dart';
import 'conversation.dart';

/// A closed set: no route lookup, slot or page builder from the other frontend.
enum Destination { chat, history, tools, settings }

class MiuixFrontend extends StatelessWidget {
  const MiuixFrontend({
    super.key,
    required this.mode,
    required this.fontScale,
    this.fontFamily,
    this.fallback = const [],
    this.locale,
    required this.ready,
    required this.status,
    this.error,
    required this.retry,
    required this.saveMode,
    required this.saveScale,
    required this.switchToMaterial,
    this.detachedChat,
    this.model,
  });
  final String mode, status;
  final double fontScale;
  final String? fontFamily;
  final List<String> fallback;
  final Locale? locale;
  final bool ready;
  final Object? error;
  final Future<void> Function() retry, switchToMaterial;
  final Future<void> Function(String) saveMode;
  final Future<void> Function(double) saveScale;
  final ChatViewModel? detachedChat, model;
  MiuixFrontendConfig get frontendConfig => MiuixFrontendConfig(
    mode: mode,
    fontScale: fontScale,
    saveMode: saveMode,
    saveScale: saveScale,
    switchToMaterial: switchToMaterial,
  );

  @override
  Widget build(BuildContext context) => WidgetsApp(
    title: 'Operit2',
    color: const Color(0xff3482ff),
    debugShowCheckedModeBanner: false,
    locale: locale,
    supportedLocales: AppLocalizations.supportedLocales,
    localizationsDelegates: const [AppLocalizations.delegate],
    pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
      settings: settings,
      pageBuilder: (context, _, _) => builder(context),
      transitionsBuilder: (context, a, _, child) => SlideTransition(
        position: Tween(
          begin: const Offset(1, 0),
          end: Offset.zero,
        ).chain(CurveTween(curve: MiuixMotion.sinOut)).animate(a),
        child: child,
      ),
    ),
    builder: (context, child) {
      final media = MediaQuery.of(context);
      final dark =
          mode == 'dark' ||
          mode == 'system' && media.platformBrightness == Brightness.dark;
      final data = MiuixThemeData.of(
        dark ? Brightness.dark : Brightness.light,
        fontWeightAdjustment: media.boldText ? 100 : 0,
      );
      return AnnotatedRegion<SystemUiOverlayStyle>(
        value: (dark ? SystemUiOverlayStyle.light : SystemUiOverlayStyle.dark)
            .copyWith(
              statusBarColor: const Color(0x00000000),
              systemNavigationBarColor: data.colors.background,
            ),
        child: MiuixTheme(
          data: data,
          child: ScrollConfiguration(
            behavior: const _Scroll(),
            child: MediaQuery(
              data: media.copyWith(
                textScaler: TextScaler.linear(
                  media.textScaler.scale(16) / 16 * fontScale,
                ),
              ),
              child: DefaultTextStyle(
                style: data.textStyles.main.copyWith(
                  fontFamily: fontFamily,
                  fontFamilyFallback: fallback,
                  color: data.colors.onBackground,
                  decoration: TextDecoration.none,
                ),
                child: ColoredBox(color: data.colors.background, child: child!),
              ),
            ),
          ),
        ),
      );
    },
    home: ready && error == null
        ? _Session(this)
        : Builder(
            builder: (ctx) => SafeArea(
              child: Center(
                child: SingleChildScrollView(
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      if (error == null) const MiuixCircularProgressIndicator(),
                      MiuixText(error?.toString() ?? status),
                      if (error != null) ...[
                        MiuixTextButton(ctx.l10n.retry, onPressed: retry),
                        MiuixTextButton(
                          ctx.l10n.settingsAppearanceUiEngineMaterial,
                          onPressed: switchToMaterial,
                        ),
                      ],
                    ],
                  ),
                ),
              ),
            ),
          ),
  );
}

class _Scroll extends ScrollBehavior {
  const _Scroll();
  @override
  ScrollPhysics getScrollPhysics(BuildContext context) =>
      const BouncingScrollPhysics(parent: AlwaysScrollableScrollPhysics());
  @override
  Widget buildOverscrollIndicator(
    BuildContext context,
    Widget child,
    ScrollableDetails details,
  ) => child;
}

class _Session extends StatefulWidget {
  const _Session(this.config);
  final MiuixFrontend config;
  @override
  State<_Session> createState() => _SessionState();
}

class _SessionState extends State<_Session> {
  late final model =
      widget.config.detachedChat ?? widget.config.model ?? ChatViewModel();
  late Future<bool> consent = _readConsent();
  static const file = 'onboarding_preferences',
      key = 'accepted_agreement_version';
  Future<bool> _readConsent() async =>
      await model.clients.preferencesPreferenceStorageManager.getPreference(
        fileName: file,
        key: key,
      ) ==
      OnboardingAgreement.version;
  Future<void> accept() async {
    await model.clients.preferencesPreferenceStorageManager.setPreference(
      fileName: file,
      key: key,
      value: OnboardingAgreement.version,
    );
    if (mounted) {
      setState(() {
        consent = Future.value(true);
      });
    }
  }

  @override
  Widget build(BuildContext context) => FutureBuilder<bool>(
    future: consent,
    builder: (context, result) {
      if (result.data == true) {
        return MiuixHome(
          config: widget.config.frontendConfig,
          model: model,
          detached: widget.config.detachedChat != null,
        );
      }
      final l = context.l10n;
      return SafeArea(
        child: Padding(
          padding: const EdgeInsets.all(20),
          child: Column(
            children: [
              MiuixText(
                l.onboardingAgreementTitle,
                style: MiuixTheme.of(context).textStyles.title2,
              ),
              Expanded(
                child: result.hasError
                    ? Center(child: Text(result.error.toString()))
                    : result.hasData
                    ? ListView(
                        children: [
                          for (final paragraph
                              in OnboardingAgreement
                                      .paragraphs[Localizations.localeOf(
                                    context,
                                  ).languageCode] ??
                                  OnboardingAgreement.paragraphs['en']!)
                            Padding(
                              padding: const EdgeInsets.only(top: 15),
                              child: MiuixText(paragraph),
                            ),
                        ],
                      )
                    : const Center(child: MiuixCircularProgressIndicator()),
              ),
              if (result.hasError)
                MiuixTextButton(
                  l.retry,
                  onPressed: () => setState(() {
                    consent = _readConsent();
                  }),
                ),
              if (result.hasData)
                MiuixTextButton(
                  l.onboardingAgree,
                  onPressed: () => guard(context, accept),
                ),
              MiuixTextButton(
                l.settingsAppearanceUiEngineMaterial,
                onPressed: widget.config.switchToMaterial,
              ),
            ],
          ),
        ),
      );
    },
  );
}

class MiuixFrontendConfig {
  const MiuixFrontendConfig({
    required this.mode,
    required this.fontScale,
    required this.saveMode,
    required this.saveScale,
    required this.switchToMaterial,
  });
  final String mode;
  final double fontScale;
  final Future<void> Function(String) saveMode;
  final Future<void> Function(double) saveScale;
  final Future<void> Function() switchToMaterial;
}
