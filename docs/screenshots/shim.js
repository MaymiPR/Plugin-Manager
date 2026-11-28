// Stand-in for window.__TAURI__ so the real UI can run in a plain browser
// with sample data (overview built by `cargo run --example overview_json`).
(() => {
  const listeners = {};
  const vendor = () => ({
    formats: ["au", "vst3"], plugin_scope: "system", custom_dirs: {},
    install_standalone: false, install_aax_dsp: false, show_legacy: false,
    library_root: "/Volumes/Music SSD", library_overrides: {}, library_search_dirs: [],
  });
  const settings = {
    vendors: { ample: vendor(), sonnox: vendor() },
    download_dir: "/Users/you/Downloads/Plugin Manager",
    keep_installers: false, max_parallel_downloads: 3,
  };
  const handlers = {
    get_overview: () => window.__OVERVIEW__,
    get_settings: () => settings,
    measure_sizes: () => ({}),
    remote_sizes: () => ({}),
    sonnox_aliases: () => [],
    drive_report: () => [],
    install: () => null,
    check_library_path: () => null,
    "plugin:dialog|ask": () => true,
  };
  window.__TAURI__ = {
    core: {
      invoke: async (cmd, args) => {
        if (cmd in handlers) return structuredClone(handlers[cmd](args));
        return null;
      },
    },
    event: {
      listen: async (name, cb) => { (listeners[name] ||= []).push(cb); return () => {}; },
    },
  };
  window.__emit = (name, payload) => (listeners[name] || []).forEach((cb) => cb({ payload }));
})();
