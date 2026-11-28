{{flutter_js}}
{{flutter_build_config}}

if (_flutter.buildConfig.builds.some(build => build.compileTarget === "dartdevc")) {
  document.title = "Operit2 Debug";
  document.querySelector('meta[name="apple-mobile-web-app-title"]').content = document.title;
  document.querySelector('link[rel="manifest"]').href = "manifest.debug.json";
}

// Load the exact engine font resources staged and verified by the build.
_flutter.loader.load({
  config: { fontFallbackBaseUrl: new URL("fonts/", document.baseURI).href },
});
