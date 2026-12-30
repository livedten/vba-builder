"""Optional local Tk front end for the Rust CLI. No macro execution or shell."""
from pathlib import Path
import argparse
import queue
import subprocess
import threading
import os

# Field kinds: existing file, existing folder, new file, new folder, text.
OPERATIONS = {
    "Inspect VBA": ("inspect", (("Project", "file"),)),
    "Validate VBA": ("validate", (("Project", "file"),)),
    "Create raw VBA": ("create-project", (("Manifest", "file"), ("New .bin", "save"))),
    "Create SWP (experimental)": ("create-swp", (("Manifest", "file"), ("New .swp", "save"))),
    "Export source project": ("export-project", (("Project", "file"), ("New source folder", "newdir"))),
    "Export project with FRM / FRX": ("export-project-full", (("Project", "file"), ("New source folder", "newdir"))),
    "Rebuild from source project": ("build-project", (("Template", "file"), ("Source folder", "dir"), ("New output", "save"))),
    "Inspect Office": ("office-inspect", (("Office file", "file"),)),
    "Extract Office VBA": ("office-extract", (("Office file", "file"), ("New .bin", "save"))),
    "Replace Office module": ("office-replace", (("Office file", "file"), ("Module", "text"), ("Source", "file"), ("New Office file", "save"))),
    "Audit Windows x64 references": ("audit-references", (("Project", "file"),)),
    "Plan Windows x64 reference paths": ("plan-reference-paths", (("Project .swp or .bin", "file"), ("New local TOML plan", "save"))),
    "Apply Windows x64 reference paths": ("apply-reference-paths", (("Project .swp or .bin", "file"), ("Reviewed local plan", "file"), ("New project", "save"))),
    "Create diagnostic report": ("diagnose", (("Project", "file"), ("New report", "save"))),
    "Compare VBA projects": ("compare-projects", (("First project", "file"), ("Second project", "file"))),
    "Verify build reproducibility": ("verify-build", (("Manifest", "file"), ("Format (swp or bin)", "text"))),
    "Create native host test kit": ("make-host-kit", (("New kit folder", "newdir"),)),
    "Create SWP differential probe": ("make-rebuild-probe", (("Project", "file"), ("New probe folder", "newdir"))),
    "Check SWP differential probe": ("check-rebuild-probe", (("Probe folder", "dir"),)),
    "Check local test report": ("check-host-report", (("Report TOML", "file"), ("Tested artifact", "file"))),
    "List references": ("list-references", (("Project", "file"),)),
    "Copy compatible references": ("copy-references", (("Empty-reference project", "file"), ("Donor project", "file"), ("New project", "save"))),
    "Add registered reference": ("add-reference", (("Project", "file"), ("Reference TOML", "file"), ("New project", "save"))),
    "Remove registered reference": ("remove-reference", (("Project", "file"), ("Reference name", "text"), ("New project", "save"))),
    "Import FRM/FRX": ("add-vbe-form", (("Project", "file"), ("Form .frm", "file"), ("Resources .frx", "file"), ("Code page", "text"), ("New project", "save"))),
    "Validate folder": ("batch-validate", (("Folder", "dir"),)),
    "Create SWP batch (experimental)": ("batch-create-swp", (("Projects folder", "dir"), ("New output folder", "newdir"))),
}


def command(cli, operation, values):
    """Build only allowlisted argv; no shell expansion or executable macro files."""
    verb, fields = OPERATIONS[operation]
    if len(values) != len(fields) or any(not v.strip() for v in values):
        raise ValueError("Fill in all fields.")
    return [str(cli), verb, *values]


def default_cli():
    name = "vba-builder.exe" if os.name == "nt" else "vba-builder"
    here = Path(__file__).resolve().parent
    for candidate in (here / name, here.parent / "target" / "release" / name):
        if candidate.is_file():
            return candidate
    return here / name


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=default_cli())
    args = parser.parse_args()
    # Deferred import lets the command mapping be tested without a display/Tk.
    import tkinter as tk
    from tkinter import ttk, filedialog, messagebox

    root = tk.Tk()
    root.title("VBA Builder — experimental")
    root.geometry("770x620")
    root.minsize(630, 510)
    style = ttk.Style(root)
    style.configure("Title.TLabel", font=("TkDefaultFont", 17, "bold"))
    outer = ttk.Frame(root, padding=18)
    outer.pack(fill="both", expand=True)
    ttk.Label(outer, text="VBA Builder", style="Title.TLabel").pack(anchor="w")
    ttk.Label(outer, text="Offline structural operations • Native VBA host testing required").pack(anchor="w", pady=(3, 14))
    ttk.Label(outer, text="Operation").pack(anchor="w")
    var = tk.StringVar(value=next(iter(OPERATIONS)))
    combo = ttk.Combobox(outer, state="readonly", textvariable=var, values=list(OPERATIONS))
    combo.pack(fill="x", pady=(3, 10))
    fields_box = ttk.Frame(outer)
    fields_box.pack(fill="x")
    fields_box.columnconfigure(1, weight=1)
    values = []
    output = tk.Text(outer, height=9, wrap="word", state="disabled", padx=8, pady=8)
    results = queue.Queue()
    busy = False

    def choose(value, kind):
        if kind == "file":
            path = filedialog.askopenfilename()
        elif kind == "dir":
            path = filedialog.askdirectory()
        elif kind == "newdir":
            # Parent selection + explicit new folder name in editable text field.
            parent = filedialog.askdirectory()
            path = str(Path(parent) / "new-output") if parent else ""
        else:
            path = filedialog.asksaveasfilename()
        if path:
            value.set(path)

    def update_fields(*_):
        for widget in fields_box.winfo_children():
            widget.destroy()
        values.clear()
        for row, (label, kind) in enumerate(OPERATIONS[var.get()][1]):
            ttk.Label(fields_box, text=label).grid(row=row, column=0, sticky="w", pady=4)
            v = tk.StringVar()
            values.append(v)
            ttk.Entry(fields_box, textvariable=v).grid(row=row, column=1, sticky="ew", padx=(8, 6), pady=4)
            if kind != "text":
                ttk.Button(fields_box, text="Browse", command=lambda v=v, k=kind: choose(v, k)).grid(row=row, column=2, pady=4)

    def show(text):
        output.configure(state="normal")
        output.delete("1.0", "end")
        output.insert("1.0", text)
        output.configure(state="disabled")

    def worker(argv):
        try:
            p = subprocess.run(argv, shell=False, stdin=subprocess.DEVNULL, capture_output=True,
                               text=True, encoding="utf-8", errors="replace", timeout=600)
            results.put((p.returncode, p.stdout + p.stderr))
        except (OSError, subprocess.TimeoutExpired) as exc:
            results.put((1, str(exc)))

    def run():
        nonlocal busy
        if busy:
            return
        try:
            if not args.cli.is_file():
                raise ValueError("Rust executable not found. Use --cli to select it.")
            argv = command(args.cli.resolve(), var.get(), [v.get() for v in values])
        except ValueError as exc:
            messagebox.showerror("VBA Builder", str(exc))
            return
        busy = True
        button.configure(state="disabled")
        combo.configure(state="disabled")
        show("Working locally…")
        threading.Thread(target=worker, args=(argv,), daemon=True).start()

    def poll():
        nonlocal busy
        try:
            code, text = results.get_nowait()
            busy = False
            button.configure(state="normal")
            combo.configure(state="readonly")
            show(f"Exit code: {code}\n\n{text}")
        except queue.Empty:
            pass
        root.after(100, poll)

    def close():
        if busy:
            messagebox.showinfo("VBA Builder", "Wait for the current operation to finish.")
        else:
            root.destroy()

    combo.bind("<<ComboboxSelected>>", update_fields)
    button = ttk.Button(outer, text="Run operation", command=run)
    button.pack(anchor="e", pady=(10, 10))
    ttk.Label(outer, text="Result").pack(anchor="w")
    output.pack(fill="both", expand=True, pady=(4, 0))
    update_fields()
    root.protocol("WM_DELETE_WINDOW", close)
    poll()
    root.mainloop()


if __name__ == "__main__":
    main()
