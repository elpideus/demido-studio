/* The person's theme and text size, before the first paint. A file of its own, not a script in the page: the window
   allows no script but its own files (the core's content policy). The core keeps both; this is what they were on the
   last visit (src/data/settings.ts). */
try {
  var s = JSON.parse(localStorage.getItem('demido-core-settings') || '{}')
  var el = document.documentElement
  if (s['appearance.theme'] === 'dark' || s['appearance.theme'] === 'light') el.dataset.theme = s['appearance.theme']
  if (s['appearance.textSize']) el.style.fontSize = s['appearance.textSize'] + '%'
} catch (e) {}
