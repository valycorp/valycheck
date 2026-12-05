// The theme: dark or light. Runs before the stylesheets, so the page never
// flashes the other one. The visitor's choice is kept where Basecoat's own
// theme switcher keeps it (`themeMode`), and the dark theme is the `dark`
// class on <html>, as in Basecoat.
(() => {
    const root = document.documentElement;
    const system = window.matchMedia("(prefers-color-scheme: dark)");

    // The visitor's choice, or null when storage is blocked or none is saved.
    const stored = () => {
        try {
            return window.localStorage.getItem("themeMode");
        } catch {
            return null;
        }
    };

    const apply = (dark) => root.classList.toggle("dark", dark);
    const choice = stored();
    apply(choice === "dark" || (choice !== "light" && system.matches));

    // A listener on `document` outlives htmx replacing the page's body.
    document.addEventListener("click", (event) => {
        if (!event.target.closest(".theme-toggle")) return;
        const dark = !root.classList.contains("dark");
        apply(dark);
        try {
            window.localStorage.setItem("themeMode", dark ? "dark" : "light");
        } catch {
            // The choice lasts for this page only.
        }
    });

    // Until the visitor chooses, the system decides, and may change its mind.
    system.addEventListener("change", (event) => {
        const choice = stored();
        if (choice !== "dark" && choice !== "light") apply(event.matches);
    });
})();
