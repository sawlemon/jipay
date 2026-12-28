// Apply a stored manual theme before first paint. External file (not inline) because
// the app CSP is script-src 'self'. No stored choice = follow prefers-color-scheme in CSS.
try {
  var t = localStorage.getItem("jipay-theme");
  if (t === "dark" || t === "light") document.documentElement.dataset.theme = t;
} catch (e) {}
