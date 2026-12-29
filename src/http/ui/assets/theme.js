(() => {
  const key = 'pockettrace-theme';
  const root = document.documentElement;
  let preference;
  try {
    if (typeof window.matchMedia === 'function') {
      preference = window.matchMedia('(prefers-color-scheme: dark)');
    }
  } catch {
    // Keep the light default when system preference is unavailable.
  }
  const prefersDark = () => Boolean(preference && preference.matches);
  const allowed = value => value === 'light' || value === 'dark';
  let choice = null;

  const storedChoice = () => {
    try {
      const storage = window.localStorage;
      const value = storage.getItem(key);
      return allowed(value) ? value : null;
    } catch {
      return null;
    }
  };
  const apply = theme => {
    root.dataset.theme = theme;
    const button = document.querySelector('.theme-toggle');
    if (button) {
      button.textContent = theme === 'dark' ? 'Light theme' : 'Dark theme';
      button.setAttribute('aria-pressed', String(theme === 'dark'));
    }
  };
  const saved = storedChoice();
  if (saved) choice = saved;
  apply(choice || (prefersDark() ? 'dark' : 'light'));

  document.addEventListener('DOMContentLoaded', () => {
    const button = document.querySelector('.theme-toggle');
    if (button) {
      button.hidden = false;
      apply(root.dataset.theme);
      button.addEventListener('click', () => {
        choice = root.dataset.theme === 'dark' ? 'light' : 'dark';
        apply(choice);
        try {
          window.localStorage.setItem(key, choice);
        } catch {
          // Theme remains active for this page when storage is blocked.
        }
      });
    }
  });

  const updateSystem = () => {
    if (!choice) apply(prefersDark() ? 'dark' : 'light');
  };
  if (preference && typeof preference.addEventListener === 'function') {
    preference.addEventListener('change', updateSystem);
  } else if (preference && typeof preference.addListener === 'function') {
    preference.addListener(updateSystem);
  }

  window.addEventListener('storage', event => {
    if (event.key !== key && event.key !== null) return;
    choice = allowed(event.newValue) ? event.newValue : null;
    if (choice) apply(choice);
    else updateSystem();
  });
})();
