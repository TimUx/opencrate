// SPDX-License-Identifier: GPL-3.0-or-later
// Minimal reactive i18n: flat JSON dictionaries, English fallback, `{name}` placeholders.
import de from '../i18n/de.json';
import en from '../i18n/en.json';

export type Locale = 'de' | 'en';
export type MessageKey = keyof typeof en;

const dictionaries: Record<Locale, Record<string, string>> = { de, en };
const STORAGE_KEY = 'opencrate.locale';

function initialLocale(): Locale {
  try {
    const saved = localStorage.getItem(STORAGE_KEY);
    if (saved === 'de' || saved === 'en') return saved;
  } catch {
    // storage unavailable – ignore
  }
  return navigator.language.toLowerCase().startsWith('de') ? 'de' : 'en';
}

export const i18n = $state({ locale: initialLocale() });

export function setLocale(locale: Locale) {
  i18n.locale = locale;
  document.documentElement.lang = locale;
  try {
    localStorage.setItem(STORAGE_KEY, locale);
  } catch {
    // ignore
  }
}

export function t(key: MessageKey, params: Record<string, string | number> = {}): string {
  const text = dictionaries[i18n.locale][key] ?? dictionaries.en[key] ?? key;
  return text.replace(/\{(\w+)\}/g, (_, name: string) => String(params[name] ?? `{${name}}`));
}
