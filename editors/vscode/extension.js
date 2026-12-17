const vscode = require('vscode');
const { spawn, execFile } = require('child_process');

class LspClient {
  constructor(executablePath, diagnosticsCollection, outputChannel) {
    this.executablePath = executablePath;
    this.diagnostics = diagnosticsCollection;
    this.output = outputChannel;
    this.proc = null;
    this.nextId = 1;
    this.pending = new Map();
    this.buffer = Buffer.alloc(0);
    this.openedDocs = new Set();
    this.initialized = false;
    this.initPromise = null;
  }

  start() {
    if (this.proc) return this.initPromise;
    this.proc = spawn(this.executablePath, ['lsp'], { stdio: ['pipe', 'pipe', 'pipe'] });

    this.proc.stdout.on('data', (chunk) => {
      this.buffer = Buffer.concat([this.buffer, chunk]);
      this._drainMessages();
    });

    this.proc.stderr.on('data', (chunk) => {
      this.output.appendLine(`[lsp stderr] ${chunk.toString('utf8').trimEnd()}`);
    });

    this.proc.on('exit', (code) => {
      this.output.appendLine(`transcrpt lsp exited with code ${code}`);
      this.proc = null;
      this.initialized = false;
      this.openedDocs.clear();
      for (const [, entry] of this.pending) {
        entry.reject(new Error('LSP server exited'));
      }
      this.pending.clear();
    });

    this.initPromise = this.sendRequest('initialize', {
      processId: process.pid,
      rootUri: null,
      capabilities: {}
    }).then(() => {
      this.sendNotification('initialized', {});
      this.initialized = true;
      for (const doc of vscode.workspace.textDocuments) {
        if (doc.uri.scheme === 'file') {
          this.didOpen(doc);
        }
      }
    }).catch((err) => {
      this.output.appendLine(`LSP initialize error: ${err.message}`);
    });

    return this.initPromise;
  }

  stop() {
    if (!this.proc) return;
    try {
      this.proc.kill();
    } catch (_) {}
    this.proc = null;
    this.initialized = false;
    this.openedDocs.clear();
  }

  _drainMessages() {
    while (true) {
      const headerEnd = this.buffer.indexOf('\r\n\r\n');
      if (headerEnd === -1) break;
      const header = this.buffer.slice(0, headerEnd).toString('ascii');
      const match = /Content-Length:\s*(\d+)/i.exec(header);
      if (!match) {
        this.buffer = this.buffer.slice(headerEnd + 4);
        continue;
      }
      const len = parseInt(match[1], 10);
      const totalLen = headerEnd + 4 + len;
      if (this.buffer.length < totalLen) break;

      const body = this.buffer.slice(headerEnd + 4, totalLen).toString('utf8');
      this.buffer = this.buffer.slice(totalLen);

      try {
        const msg = JSON.parse(body);
        this._handleMessage(msg);
      } catch (err) {
        this.output.appendLine(`Invalid JSON from LSP: ${err.message}`);
      }
    }
  }

  _handleMessage(msg) {
    if (Object.prototype.hasOwnProperty.call(msg, 'id')) {
      const entry = this.pending.get(msg.id);
      if (entry) {
        this.pending.delete(msg.id);
        if (msg.error) {
          entry.reject(new Error(msg.error.message || 'LSP error'));
        } else {
          entry.resolve(msg.result);
        }
      }
      return;
    }

    if (msg.method === 'textDocument/publishDiagnostics' && msg.params) {
      const uri = vscode.Uri.parse(msg.params.uri);
      const items = (msg.params.diagnostics || []).map((d) => {
        const range = new vscode.Range(
          new vscode.Position(d.range.start.line, d.range.start.character),
          new vscode.Position(d.range.end.line, d.range.end.character)
        );
        const sev = d.severity === 2
          ? vscode.DiagnosticSeverity.Warning
          : vscode.DiagnosticSeverity.Error;
        const diag = new vscode.Diagnostic(range, d.message, sev);
        diag.source = d.source || 'transcrpt';
        if (d.code !== undefined) diag.code = d.code;
        return diag;
      });
      this.diagnostics.set(uri, items);
    }
  }

  _write(payload) {
    if (!this.proc || !this.proc.stdin.writable) return false;
    const json = JSON.stringify(payload);
    const bytes = Buffer.byteLength(json, 'utf8');
    this.proc.stdin.write(`Content-Length: ${bytes}\r\n\r\n${json}`, 'utf8');
    return true;
  }

  sendNotification(method, params) {
    this._write({ jsonrpc: '2.0', method, params });
  }

  sendRequest(method, params, timeoutMs = 3000) {
    if (!this.proc) {
      this.start();
    }
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(new Error(`LSP request '${method}' timed out`));
      }, timeoutMs);

      this.pending.set(id, {
        resolve: (res) => { clearTimeout(timer); resolve(res); },
        reject: (err) => { clearTimeout(timer); reject(err); }
      });

      if (!this._write({ jsonrpc: '2.0', id, method, params })) {
        clearTimeout(timer);
        this.pending.delete(id);
        reject(new Error('LSP stdin not writable'));
      }
    });
  }

  async ensureSynced(doc) {
    if (doc.uri.scheme !== 'file') return;
    await this.start();
    const key = doc.uri.toString();
    if (!this.openedDocs.has(key)) {
      this.didOpen(doc);
    } else {
      this.didChange(doc);
    }
  }

  didOpen(doc) {
    if (doc.uri.scheme !== 'file' || !this.proc) return;
    const key = doc.uri.toString();
    this.openedDocs.add(key);
    this.sendNotification('textDocument/didOpen', {
      textDocument: {
        uri: key,
        languageId: doc.languageId,
        version: doc.version,
        text: doc.getText()
      }
    });
  }

  didChange(doc) {
    if (doc.uri.scheme !== 'file' || !this.proc) return;
    const key = doc.uri.toString();
    if (!this.openedDocs.has(key)) {
      this.didOpen(doc);
      return;
    }
    this.sendNotification('textDocument/didChange', {
      textDocument: { uri: key, version: doc.version },
      contentChanges: [{ text: doc.getText() }]
    });
  }

  didClose(doc) {
    const key = doc.uri.toString();
    this.openedDocs.delete(key);
    this.diagnostics.delete(doc.uri);
    if (this.proc) {
      this.sendNotification('textDocument/didClose', {
        textDocument: { uri: key }
      });
    }
  }
}

function execCli(execPath, cliArgs) {
  return new Promise((resolve, reject) => {
    execFile(execPath, cliArgs, (err, stdout, stderr) => {
      if (err) {
        reject(new Error((stderr || stdout || err.message).trim()));
      } else {
        resolve(stdout);
      }
    });
  });
}

function toVscodeEdits(edits) {
  return (edits || []).map((e) => new vscode.TextEdit(
    new vscode.Range(
      new vscode.Position(e.range.start.line, e.range.start.character),
      new vscode.Position(e.range.end.line, e.range.end.character)
    ),
    e.newText
  ));
}

function activate(context) {
  const output = vscode.window.createOutputChannel('transcrpt');
  const diagnostics = vscode.languages.createDiagnosticCollection('transcrpt');
  const config = vscode.workspace.getConfiguration('transcrpt');
  const execPath = config.get('executablePath', 'transcrpt');

  const client = new LspClient(execPath, diagnostics, output);
  client.start();

  const debounceTimers = new Map();

  context.subscriptions.push(
    diagnostics,
    output,
    vscode.workspace.onDidOpenTextDocument((doc) => {
      if (doc.uri.scheme === 'file') client.didOpen(doc);
    }),
    vscode.workspace.onDidChangeTextDocument((event) => {
      const doc = event.document;
      if (doc.uri.scheme !== 'file') return;
      const key = doc.uri.toString();
      clearTimeout(debounceTimers.get(key));
      debounceTimers.set(key, setTimeout(() => {
        client.didChange(doc);
      }, 150));
    }),
    vscode.workspace.onDidCloseTextDocument((doc) => {
      clearTimeout(debounceTimers.get(doc.uri.toString()));
      client.didClose(doc);
    }),
    vscode.workspace.onWillSaveTextDocument((event) => {
      const doc = event.document;
      if (doc.uri.scheme !== 'file') return;
      const autoFix = vscode.workspace.getConfiguration('transcrpt').get('autoFixOnSave', true);
      if (!autoFix) return;
      event.waitUntil((async () => {
        try {
          await client.ensureSynced(doc);
          const edits = await client.sendRequest('textDocument/formatting', {
            textDocument: { uri: doc.uri.toString() },
            options: { tabSize: 4, insertSpaces: true }
          }, 1500);
          return toVscodeEdits(edits);
        } catch (_) {
          return [];
        }
      })());
    }),
    vscode.languages.registerCompletionItemProvider(
      { scheme: 'file' },
      {
        async provideCompletionItems(doc, position) {
          try {
            await client.ensureSynced(doc);
            const res = await client.sendRequest('textDocument/completion', {
              textDocument: { uri: doc.uri.toString() },
              position: { line: position.line, character: position.character }
            });
            const list = Array.isArray(res) ? res : (res && res.items) || [];
            return list.map((it) => {
              const item = new vscode.CompletionItem(it.label, it.kind || vscode.CompletionItemKind.Text);
              if (it.detail) item.detail = it.detail;
              if (it.insertText) {
                item.insertText = it.insertTextFormat === 2
                  ? new vscode.SnippetString(it.insertText)
                  : it.insertText;
              }
              return item;
            });
          } catch (_) {
            return [];
          }
        }
      },
      '.', '|', '{', ':'
    ),
    vscode.languages.registerHoverProvider(
      { scheme: 'file' },
      {
        async provideHover(doc, position) {
          try {
            await client.ensureSynced(doc);
            const res = await client.sendRequest('textDocument/hover', {
              textDocument: { uri: doc.uri.toString() },
              position: { line: position.line, character: position.character }
            });
            if (!res || !res.contents) return null;
            const val = typeof res.contents === 'string' ? res.contents : res.contents.value;
            return new vscode.Hover(new vscode.MarkdownString(val));
          } catch (_) {
            return null;
          }
        }
      }
    ),
    vscode.languages.registerCodeActionsProvider(
      { scheme: 'file' },
      {
        async provideCodeActions(doc, range) {
          try {
            await client.ensureSynced(doc);
            const res = await client.sendRequest('textDocument/codeAction', {
              textDocument: { uri: doc.uri.toString() },
              range: {
                start: { line: range.start.line, character: range.start.character },
                end: { line: range.end.line, character: range.end.character }
              },
              context: { diagnostics: [] }
            });
            return (res || []).map((a) => {
              const kind = a.kind === 'source.fixAll'
                ? vscode.CodeActionKind.SourceFixAll
                : vscode.CodeActionKind.QuickFix;
              const action = new vscode.CodeAction(a.title, kind);
              action.isPreferred = Boolean(a.isPreferred);
              if (a.edit && a.edit.changes) {
                const wsEdit = new vscode.WorkspaceEdit();
                for (const [u, edits] of Object.entries(a.edit.changes)) {
                  wsEdit.set(vscode.Uri.parse(u), toVscodeEdits(edits));
                }
                action.edit = wsEdit;
              }
              return action;
            });
          } catch (_) {
            return [];
          }
        }
      }
    ),
    vscode.languages.registerDocumentFormattingEditProvider(
      { scheme: 'file' },
      {
        async provideDocumentFormattingEdits(doc) {
          try {
            await client.ensureSynced(doc);
            const edits = await client.sendRequest('textDocument/formatting', {
              textDocument: { uri: doc.uri.toString() },
              options: { tabSize: 4, insertSpaces: true }
            });
            return toVscodeEdits(edits);
          } catch (_) {
            return [];
          }
        }
      }
    ),
    vscode.commands.registerCommand('transcrpt.fixFile', async () => {
      const editor = vscode.window.activeTextEditor;
      if (!editor) return;
      const doc = editor.document;
      await client.ensureSynced(doc);
      const edits = await client.sendRequest('textDocument/formatting', {
        textDocument: { uri: doc.uri.toString() },
        options: { tabSize: 4, insertSpaces: true }
      });
      const vsEdits = toVscodeEdits(edits);
      if (vsEdits.length === 0) {
        vscode.window.showInformationMessage('transcrpt: No auto-fixes needed.');
        return;
      }
      const wsEdit = new vscode.WorkspaceEdit();
      wsEdit.set(doc.uri, vsEdits);
      await vscode.workspace.applyEdit(wsEdit);
    }),
    vscode.commands.registerCommand('transcrpt.runFile', async () => {
      const editor = vscode.window.activeTextEditor;
      if (!editor) return;
      const doc = editor.document;
      if (doc.isDirty) await doc.save();
      const filePath = doc.uri.fsPath;
      const firstLine = doc.lineAt(0).text;
      const dirMatch = /(?:transcrpt|transrcpt):\s*([A-Za-z0-9_.-]+)/.exec(firstLine);
      const runArgs = dirMatch ? ['run', dirMatch[1], filePath] : ['run', filePath];

      output.show(true);
      output.appendLine(`$ ${execPath} ${runArgs.join(' ')}`);
      execFile(execPath, runArgs, (err, stdout, stderr) => {
        if (stdout) output.append(stdout);
        if (stderr) output.append(stderr);
        if (err) output.appendLine(`[exit error] ${err.message}`);
      });
    }),
    vscode.commands.registerCommand('transcrpt.restartLsp', async () => {
      client.stop();
      await client.start();
      vscode.window.showInformationMessage('transcrpt language server restarted.');
    }),
    vscode.commands.registerCommand('transcrpt.selectSpec', async () => {
      try {
        const raw = await execCli(execPath, ['spec', 'list', '--json']);
        const specs = JSON.parse(raw);
        if (!Array.isArray(specs) || specs.length === 0) {
          vscode.window.showInformationMessage('transcrpt: No specs found.');
          return;
        }
        const picks = specs.map((s) => ({
          label: s.is_default ? `$(check) ${s.name}` : s.name,
          description: `${s.source_ext || '?'} -> ${s.target_ext || '?'} [${s.origin}]`,
          detail: s.description || s.path,
          specName: s.name
        }));
        const chosen = await vscode.window.showQuickPick(picks, {
          placeHolder: 'Select active default TOML spec for its source extension'
        });
        if (!chosen) return;
        const msg = await execCli(execPath, ['spec', 'use', chosen.specName]);
        for (const doc of vscode.workspace.textDocuments) {
          if (doc.uri.scheme === 'file') client.didChange(doc);
        }
        vscode.window.showInformationMessage(msg.trim());
      } catch (err) {
        vscode.window.showErrorMessage(`transcrpt: ${err.message}`);
      }
    }),
    vscode.commands.registerCommand('transcrpt.addSpec', async () => {
      try {
        const picked = await vscode.window.showOpenDialog({
          canSelectMany: false,
          filters: { 'TOML Specs': ['toml'] },
          openLabel: 'Add TOML Spec'
        });
        if (!picked || picked.length === 0) return;
        const msg = await execCli(execPath, ['spec', 'add', picked[0].fsPath, '--force']);
        for (const doc of vscode.workspace.textDocuments) {
          if (doc.uri.scheme === 'file') client.didChange(doc);
        }
        vscode.window.showInformationMessage(msg.trim());
      } catch (err) {
        vscode.window.showErrorMessage(`transcrpt: ${err.message}`);
      }
    }),
    vscode.commands.registerCommand('transcrpt.newSpec', async () => {
      try {
        const name = await vscode.window.showInputBox({
          prompt: 'Enter a name for the new TOML spec (saved to ~/.config/transcrpt/specs/)',
          placeHolder: 'mylang'
        });
        if (!name || !name.trim()) return;
        await execCli(execPath, ['spec', 'new', name.trim()]);
        const specPath = (await execCli(execPath, ['spec', 'path', name.trim()])).trim();
        const doc = await vscode.workspace.openTextDocument(vscode.Uri.file(specPath));
        await vscode.window.showTextDocument(doc);
      } catch (err) {
        vscode.window.showErrorMessage(`transcrpt: ${err.message}`);
      }
    }),
    vscode.commands.registerCommand('transcrpt.openSpec', async () => {
      try {
        const raw = await execCli(execPath, ['spec', 'list', '--json']);
        const specs = JSON.parse(raw);
        if (!Array.isArray(specs) || specs.length === 0) {
          vscode.window.showInformationMessage('transcrpt: No specs found.');
          return;
        }
        const picks = specs.map((s) => ({
          label: s.name,
          description: `${s.source_ext || '?'} -> ${s.target_ext || '?'} [${s.origin}]`,
          detail: s.path,
          specPath: s.path
        }));
        const chosen = await vscode.window.showQuickPick(picks, {
          placeHolder: 'Choose a TOML spec file to open'
        });
        if (!chosen) return;
        const doc = await vscode.workspace.openTextDocument(vscode.Uri.file(chosen.specPath));
        await vscode.window.showTextDocument(doc);
      } catch (err) {
        vscode.window.showErrorMessage(`transcrpt: ${err.message}`);
      }
    }),
    { dispose: () => client.stop() }
  );
}

function deactivate() {}

module.exports = { activate, deactivate };
