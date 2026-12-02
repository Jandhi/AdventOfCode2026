// Run commands for Nog files. Each one runs
//   cargo run --release --bin nog -- <file.nog> [input]
// as a VS Code task, so errors show up in the Problems panel. Without an input
// file the runner uses the program's own `input = read "..."`, else input.txt.
const vscode = require("vscode");
const fs = require("fs");
const path = require("path");

function activate(context) {
  const reg = (id, fn) => context.subscriptions.push(vscode.commands.registerCommand(id, fn));
  reg("nog.run", (uri) => withFile(uri, (file) => run(file, undefined)));
  reg("nog.runExample", (uri) => withFile(uri, (file) => run(file, exampleFor(file))));
  reg("nog.runInput", (uri) => withFile(uri, (file) => run(file, "input.txt")));
  reg("nog.runPick", (uri) =>
    withFile(uri, async (file) => {
      const choice = await pickInput(file);
      if (choice) run(file, choice);
    })
  );
}

async function withFile(uri, fn) {
  const target = uri instanceof vscode.Uri ? uri : vscode.window.activeTextEditor?.document.uri;
  if (!target || !target.fsPath.endsWith(".nog")) {
    vscode.window.showWarningMessage("Open a .nog file to run it.");
    return;
  }
  const doc = vscode.workspace.textDocuments.find((d) => d.uri.toString() === target.toString());
  if (doc?.isDirty) await doc.save();
  await fn(target.fsPath);
}

// `example.txt` next to the file, or `inputs/<name>.txt` (the layout of lang/examples/).
function exampleFor(file) {
  const dir = path.dirname(file);
  const own = path.join("inputs", path.basename(file, ".nog") + ".txt");
  if (!fs.existsSync(path.join(dir, "example.txt")) && fs.existsSync(path.join(dir, own))) return own;
  return "example.txt";
}

async function pickInput(file) {
  const dir = path.dirname(file);
  const list = (sub) => {
    try {
      return fs.readdirSync(path.join(dir, sub)).filter((f) => f.endsWith(".txt")).map((f) => path.join(sub, f));
    } catch {
      return [];
    }
  };
  const items = [...list("."), ...list("inputs")].map((p) => path.normalize(p));
  if (items.length === 0) {
    vscode.window.showWarningMessage(`No .txt files next to ${path.basename(file)}.`);
    return undefined;
  }
  return vscode.window.showQuickPick(items, { placeHolder: "Input file" });
}

function run(file, input) {
  const uri = vscode.Uri.file(file);
  const folder = vscode.workspace.getWorkspaceFolder(uri);
  const cwd = folder ? folder.uri.fsPath : path.dirname(file);
  const args = ["run", "--release", "--bin", "nog", "--", file, ...(input ? [input] : [])];
  const exec = new vscode.ShellExecution("cargo", args, { cwd });
  const name = input ? `${path.basename(file)} (${input})` : path.basename(file);
  const task = new vscode.Task(
    { type: "nog", file, ...(input ? { input } : {}) },
    folder ?? vscode.TaskScope.Workspace,
    name,
    "nog",
    exec,
    "$nog"
  );
  task.presentationOptions = { reveal: vscode.TaskRevealKind.Always, clear: true, focus: false };
  vscode.tasks.executeTask(task);
}

function deactivate() {}

module.exports = { activate, deactivate };
