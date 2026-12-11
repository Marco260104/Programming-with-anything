import { onLanguageChange, t } from './i18n.js';
import type { MainText } from '../../contracts/main-texts.js';

/** Translates tray menus, Session finish controls, and the Programming with anything tray notice for the main process. Literal `t()` calls keep the catalog audit able to see each key. */
export function mainTexts(): Record<MainText, string> {
  return {
    'Open': t('Open'),
    'Show browser': t('Show browser'),
    'Hide browser': t('Hide browser'),
    'Connect': t('Connect'),
    'Disconnect': t('Disconnect'),
    'Quit': t('Quit'),
    'Connected': t('Connected'),
    'No internet': t('No internet'),
    'Not connected': t('Not connected'),
    'Astra is wrapping up': t('Astra is wrapping up'),
    'Send an automatic Goal or write your next instruction.': t('Send an automatic Goal or write your next instruction.'),
    'Send Automatic Goal': t('Send Automatic Goal'),
    'Write Directly': t('Write Directly'),
    'The Programming with anything browser is still running': t('The Programming with anything browser is still running'),
    'Your chats keep going. Choose Show browser in the tray icon’s menu to bring it back.':
      t('Your chats keep going. Choose Show browser in the tray icon’s menu to bring it back.'),
    'Your chats keep going. Choose Show browser in the menu bar icon’s menu to bring it back.':
      t('Your chats keep going. Choose Show browser in the menu bar icon’s menu to bring it back.')
  };
}

/** Publishes now and after every language change; a failed hand-over leaves English texts. */
export function publishMainTexts(send: (texts: Record<string, string>) => unknown): void {
  const publish = () => { try { void Promise.resolve(send(mainTexts())).catch(() => undefined); } catch { /* English stays. */ } };
  publish();
  onLanguageChange(publish);
}
