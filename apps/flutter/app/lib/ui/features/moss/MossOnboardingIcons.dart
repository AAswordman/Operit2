// ignore_for_file: file_names
part of 'MossWelcome.dart';

// Vector artwork shared with the welcome design study. Only the monogram
// cut-outs depend on the panel's background.
const _moods = [
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48"><defs><linearGradient id="moss-tone-0" x1=".2" y1="0" x2=".8" y2="1"><stop stop-color="#ffe0a5"/><stop offset=".52" stop-color="#ff985d"/><stop offset="1" stop-color="#ff6466"/></linearGradient></defs><g fill="url(#moss-tone-0)"><g stroke="#ffa65e" stroke-width="3.2" stroke-linecap="round"><path d="M24 4v4M10 10l3.2 3.2M4 24h4m32 0h4m-9.2-10.8L38 10"/></g><circle cx="24" cy="24" r="12"/><path d="M16 20c2-4 6-6 10-5" fill="none" stroke="white" stroke-width="2.4" stroke-linecap="round" opacity=".7"/><path d="M4 32c6 0 9-3 16-3s12 5 24 2c-2 7-10 12-20 12-9 0-16-5-20-11Z" fill="#ff8b64"/><path d="M6 32c9 0 12-6 24-1 6 2 10 1 13 0" fill="none" stroke="#fff4d6" stroke-width="2.2" stroke-linecap="round"/></g></svg>',
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48"><defs><linearGradient id="moss-tone-1" x1=".2" y1="0" x2=".8" y2="1"><stop stop-color="#abe9ff"/><stop offset=".52" stop-color="#459ffd"/><stop offset="1" stop-color="#225ce7"/></linearGradient></defs><g fill="url(#moss-tone-1)"><path d="M4 19 41 5q3-1 2.3 2L34 41q-.9 3-3.5 1L19 31l-7.3 5.4 2-11-10-3Q1 21 4 19Z"/><path d="M12 36.5 14 25 39.5 8 19 29Z" fill="#d6f1ff"/><path d="m12 36.5 7-7 3 4-10 3Z" fill="#236ad1"/><path d="M19 29 40 8 22 31Z" fill="#fff" opacity=".7"/><path d="m8 20 18-7" stroke="white" opacity=".55" stroke-width="1.7" stroke-linecap="round"/></g></svg>',
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48"><defs><linearGradient id="moss-tone-2" x1=".2" y1="0" x2=".8" y2="1"><stop stop-color="#ffe683"/><stop offset=".52" stop-color="#ffbd44"/><stop offset="1" stop-color="#ff8736"/></linearGradient></defs><g fill="url(#moss-tone-2)"><g transform="rotate(-10 21 26)"><path d="m20 6 5.3 10.8a2 2 0 0 0 1.5 1.1l11.5 1.8a1.7 1.7 0 0 1 1 2.8l-8.5 8.1 1.8 11.5a1.7 1.7 0 0 1-2.3 1.7L20 38.3 9.5 43.7a1.6 1.6 0 0 1-2.4-1.8l2.2-11.4-8-8.2a1.6 1.6 0 0 1 .8-2.7L14 17.7Z"/><path d="m7 22 8.5-1.4L20 12" stroke="#fff7c4" stroke-width="2.2" stroke-linejoin="round" stroke-linecap="round" fill="none"/></g><path d="M38 1q1 7 7.5 8-6.5 1-7.5 8-1-7-7.5-8Q37 8 38 1Z" fill="#ff7968"/></g></svg>',
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48"><defs><linearGradient id="moss-tone-3" x1=".2" y1="0" x2=".8" y2="1"><stop stop-color="#d9cdff"/><stop offset=".52" stop-color="#9e87fa"/><stop offset="1" stop-color="#6857e6"/></linearGradient></defs><g fill="url(#moss-tone-3)"><circle cx="24" cy="24" r="20"/><circle cx="24" cy="24" r="16.3" stroke="#fff" stroke-opacity=".6" fill="none" stroke-width="1.5"/><path d="m34.5 12.5-6 15.8L13.5 36l6.2-16Z" fill="#fff"/><path d="m28.5 28.3-15 7.7 6.2-16Z" fill="#5542c8"/><circle cx="24" cy="24" r="2.6" fill="#b1a3ff" stroke="white"/><path d="M24 9v2m0 26v2M9 24h2m26 0h2" stroke="#fff" stroke-width="1.6" stroke-linecap="round"/></g></svg>',
];

const _marks = {
  'model':
      '<path d="M12 2 21 7v10l-9 5-9-5V7ZM3 7l9 5 9-5m-9 5v10M7.5 4.5l9 5"/>',
  'shield':
      '<path d="M12 2 3.8 5.6V11c0 4.2 3.5 8.6 8.2 11 4.7-2.4 8.2-6.8 8.2-11V5.6Z"/><path d="m8.6 11.7 2.5 2.5 4.5-5"/>',
  'spark':
      '<path d="M10 3Q9 11 2 12.5 9 14 10 22 11 14 18 12.5 11 11 10 3ZM18 2v6m-3-3h6M19 16v4m-2-2h4"/>',
  'chevron': '<path d="m9.5 5 7 7-7 7"/>',
  'sync':
      '<path d="M20 10a8.2 8.2 0 0 0-14-4L4 8m0-5v5h5m-5 6a8.2 8.2 0 0 0 14 4l2-2m0 5v-5h-5"/>',
  'check': '<path stroke-width="2.8" d="m5 12 4.4 4.4L19 7"/>',
  'dice':
      '<g transform="rotate(-13 12 12)"><rect x="3" y="3" width="18" height="18" rx="5"/><g fill="currentColor" stroke="none"><circle cx="8" cy="8" r="1.5"/><circle cx="16" cy="8" r="1.5"/><circle cx="12" cy="12" r="1.5"/><circle cx="8" cy="16" r="1.5"/><circle cx="16" cy="16" r="1.5"/></g></g>',
  'person':
      '<circle cx="12" cy="7.5" r="4.1"/><path d="M4 20c0-3.7 3.5-6 8-6s8 2.3 8 6Z"/>',
  'pen': '<path d="m4 16 12-12a2.7 2.7 0 1 1 4 4L8 20l-5 1ZM14 6l4 4"/>',
  'mark':
      '<path d="M2 15a10 10 0 0 1 20-2L2 15ZM3.6 18.1Q12 24 21 16.4L3.6 18.1" stroke="none" fill="currentColor"/><path d="M6.3 7.4 3.8 4m13.9 2.7 1.6-4"/><g fill="var(--surface)" stroke="none"><circle cx="7.8" cy="10.5" r="1.23"/><circle cx="16.1" cy="9.7" r="1.23"/></g>',
  'settings':
      '<path d="M3 7h3m5 0h10M3 17h10m5 0h3"/><circle cx="8.5" cy="7" r="2.5"/><circle cx="15.5" cy="17" r="2.5"/>',
  'shuffle':
      '<path d="M4 7h5a5 5 0 0 1 4.15 2.2l2.7 5.6a5 5 0 0 0 4.15 2.2h1m-3-3 3 3-3 3M4 17h4c2 0 2.7-.7 3.6-2.3M15 8a4 4 0 0 1 3-1h3m-3-3 3 3-3 3"/>',
  'chat':
      '<path d="M6 17C-2 10 5 3 12 3C25 3 25 19 12 19H10L5 21Z M8 11h.25M12 11h.25M16 11h.25"/>',
  'clock': '<circle cx="12" cy="12" r="9"/><path d="M12 6v6l4 2.5"/>',
  'close': '<path d="m6 6 12 12M6 18 18 6"/>',
};

Widget _icon(String mark, Color color, [double side = 18]) {
  final path = _marks[mark]!.replaceAll(
    'var(--surface)',
    color.computeLuminance() < .3 ? '#ffffff' : '#202329',
  );
  return SvgPicture.string(
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">$path</svg>',
    theme: SvgTheme(currentColor: color),
    width: side,
    height: side,
    excludeFromSemantics: true,
  );
}
