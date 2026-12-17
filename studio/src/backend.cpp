#include "backend.h"
#include "highlighter.h"
#include "theme.h"

#include <QCoreApplication>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QRegularExpression>
#include <QSaveFile>
#include <QStandardPaths>

namespace {

QVariantList jsonArrayToVariantList(const QJsonArray &arr) {
    QVariantList list;
    list.reserve(arr.size());
    for (const QJsonValue &val : arr)
        list.append(val.toObject().toVariantMap());
    return list;
}

} // namespace

Backend::Backend(const QString &transcrptBin, QObject *parent)
    : QObject(parent), m_transcrptBin(resolveTranscrptBin(transcrptBin)) {
    m_previewTimer.setSingleShot(true);
    m_previewTimer.setInterval(250);
    connect(&m_previewTimer, &QTimer::timeout, this, &Backend::refreshPreview);

    connect(&m_listProc, &QProcess::readyReadStandardOutput, this, [this] {
        m_listOut.append(m_listProc.readAllStandardOutput());
    });
    connect(&m_listProc, &QProcess::finished, this, [this](int exitCode, QProcess::ExitStatus status) {
        if (status != QProcess::NormalExit || exitCode != 0) {
            setStatus(tr("Failed to load specs list"));
            return;
        }
        const QJsonDocument doc = QJsonDocument::fromJson(m_listOut);
        if (!doc.isArray()) {
            setStatus(tr("Unexpected spec list output"));
            return;
        }
        QVariantList list;
        for (const QJsonValue &val : doc.array()) {
            const QJsonObject obj = val.toObject();
            QVariantMap row;
            row["name"] = obj.value("name").toString();
            row["path"] = obj.value("path").toString();
            row["origin"] = obj.value("origin").toString();
            row["isDefault"] = obj.value("is_default").toBool();
            row["sourceExt"] = obj.value("source_ext").toString();
            row["targetExt"] = obj.value("target_ext").toString();
            row["description"] = obj.value("description").toString();
            row["valid"] = obj.value("valid").toBool();
            list.append(row);
        }
        m_specs = list;
        emit specsChanged();

        if (!m_specs.isEmpty()) {
            const QString wanted = m_pendingSelectName.isEmpty() ? m_currentSpecName : m_pendingSelectName;
            m_pendingSelectName.clear();
            int idx = 0;
            if (!wanted.isEmpty()) {
                for (int i = 0; i < m_specs.size(); ++i) {
                    if (m_specs.at(i).toMap().value("name").toString() == wanted) {
                        idx = i;
                        break;
                    }
                }
            } else {
                for (int i = 0; i < m_specs.size(); ++i) {
                    if (m_specs.at(i).toMap().value("name").toString() == "py2rs_simple") {
                        idx = i;
                        break;
                    }
                }
            }
            selectSpec(idx);
        } else {
            setStatus(tr("No language specs found"));
        }
    });

    connect(&m_previewProc, &QProcess::readyReadStandardOutput, this, [this] {
        m_previewOut.append(m_previewProc.readAllStandardOutput());
    });
    connect(&m_previewProc, &QProcess::readyReadStandardError, this, [this] {
        m_previewErr.append(m_previewProc.readAllStandardError());
    });
    connect(&m_previewProc, &QProcess::finished, this, [this](int exitCode, QProcess::ExitStatus) {
        QString combined = QString::fromUtf8(m_previewOut);
        const QString err = QString::fromUtf8(m_previewErr);
        if (!err.isEmpty()) {
            if (!combined.isEmpty() && !combined.endsWith('\n'))
                combined.append('\n');
            combined.append(err);
        }
        if (combined.isEmpty() && exitCode == 0 && m_viewMode == 3)
            combined = tr("Spec lint passed with 0 errors and 0 warnings.");
        m_previewOutput = combined;
        emit previewOutputChanged();
    });

    connect(&m_lintProc, &QProcess::readyReadStandardOutput, this, [this] {
        m_lintOut.append(m_lintProc.readAllStandardOutput());
    });
    connect(&m_lintProc, &QProcess::readyReadStandardError, this, [this] {
        m_lintErr.append(m_lintProc.readAllStandardError());
    });
    connect(&m_lintProc, &QProcess::finished, this, [this](int exitCode, QProcess::ExitStatus) {
        const QString text = QString::fromUtf8(m_lintOut) + QString::fromUtf8(m_lintErr);
        int errs = 0;
        int warns = 0;
        for (const QString &line : text.split('\n')) {
            if (line.contains("[error]"))
                ++errs;
            else if (line.contains("[warning]"))
                ++warns;
        }
        if (exitCode != 0 && errs == 0)
            errs = 1;
        m_errorCount = errs;
        m_warningCount = warns;
        emit previewOutputChanged();
    });

    connect(&m_inspectProc, &QProcess::readyReadStandardOutput, this, [this] {
        m_inspectOut.append(m_inspectProc.readAllStandardOutput());
    });
    connect(&m_inspectProc, &QProcess::finished, this, [this](int exitCode, QProcess::ExitStatus status) {
        if (status != QProcess::NormalExit || exitCode != 0)
            return;
        const QJsonDocument doc = QJsonDocument::fromJson(m_inspectOut);
        if (!doc.isObject())
            return;
        const QJsonObject obj = doc.object();
        m_isSugarSpec = obj.value("is_sugar").toBool(true);
        m_languageInfo = obj.value("language").toObject().toVariantMap();
        m_syntaxRules = jsonArrayToVariantList(obj.value("syntax").toArray());
        m_expressionRules = jsonArrayToVariantList(obj.value("expressions").toArray());
        m_operatorMappings = jsonArrayToVariantList(obj.value("operators").toArray());
        m_typeMappings = jsonArrayToVariantList(obj.value("types").toArray());
        m_builtinMappings = jsonArrayToVariantList(obj.value("builtins").toArray());
        m_methodMappings = jsonArrayToVariantList(obj.value("methods").toArray());
        emit visualModelChanged();
    });

    connect(&m_visualEditProc, &QProcess::readyReadStandardOutput, this, [this] {
        m_visualOut.append(m_visualEditProc.readAllStandardOutput());
    });
    connect(&m_visualEditProc, &QProcess::readyReadStandardError, this, [this] {
        m_visualErr.append(m_visualEditProc.readAllStandardError());
    });
    connect(&m_visualEditProc, &QProcess::finished, this, [this](int exitCode, QProcess::ExitStatus status) {
        const QString err = QString::fromUtf8(m_visualErr).trimmed();
        if (status == QProcess::NormalExit && exitCode == 0 && !m_visualOut.isEmpty()) {
            setSpecContent(QString::fromUtf8(m_visualOut));
            if (!m_visualDoneMsg.isEmpty())
                setStatus(m_visualDoneMsg);
            refreshVisualModel();
        } else if (!err.isEmpty()) {
            setStatus(err);
        }
        m_visualDoneMsg.clear();
    });

    connect(&m_actionProc, &QProcess::readyReadStandardOutput, this, [this] {
        m_actionOut.append(m_actionProc.readAllStandardOutput());
    });
    connect(&m_actionProc, &QProcess::readyReadStandardError, this, [this] {
        m_actionErr.append(m_actionProc.readAllStandardError());
    });
    connect(&m_actionProc, &QProcess::finished, this, [this](int exitCode, QProcess::ExitStatus status) {
        setBusy(false);
        const QString out = QString::fromUtf8(m_actionOut).trimmed();
        const QString err = QString::fromUtf8(m_actionErr).trimmed();
        const QString kind = m_actionKind;
        const QString arg = m_actionArg;
        const QString tempOut = m_actionTempOut;
        m_actionKind.clear();
        m_actionArg.clear();
        m_actionTempOut.clear();

        const bool ok = (status == QProcess::NormalExit && exitCode == 0);
        if (kind == "run" || kind == "test") {
            QString combined = QString::fromUtf8(m_actionOut);
            if (!m_actionErr.isEmpty()) {
                if (!combined.isEmpty() && !combined.endsWith('\n'))
                    combined.append('\n');
                combined.append(QString::fromUtf8(m_actionErr));
            }
            m_runOutput = combined.isEmpty() ? tr("(no output)") : combined;
            emit runOutputChanged();
            setPageIndex(0);
            setViewMode(4);
            if (kind == "test")
                setStatus(ok ? tr("Spec tests passed") : tr("Spec tests failed"));
            else
                setStatus(ok ? tr("Run completed") : tr("Run failed"));
        } else if (kind == "clone") {
            if (ok) {
                setStatus(tr("Cloned spec to user specs"));
                refreshSpecs(arg);
            } else {
                setStatus(err.isEmpty() ? out : err);
            }
        } else if (kind == "use") {
            if (ok) {
                setStatus(tr("Updated default spec"));
                refreshSpecs(m_currentSpecName);
            } else {
                setStatus(err.isEmpty() ? out : err);
            }
        } else if (kind == "fix") {
            QFile fixedFile(tempOut);
            if (fixedFile.exists() && fixedFile.open(QIODevice::ReadOnly)) {
                const QString fixedText = QString::fromUtf8(fixedFile.readAll());
                if (!fixedText.isEmpty() && fixedText != m_specContent) {
                    setSpecContent(fixedText);
                    setStatus(tr("Applied auto-fixes to buffer"));
                } else {
                    setStatus(tr("No auto-fixes needed"));
                }
            } else {
                setStatus(out.isEmpty() ? (err.isEmpty() ? tr("No auto-fixes needed") : err) : out);
            }
            refreshVisualModel();
            refreshPreview();
        }
    });

    QTimer::singleShot(0, this, [this]() { refreshSpecs(); });
}

Backend::~Backend() {
    stopProcess(&m_listProc);
    stopProcess(&m_previewProc);
    stopProcess(&m_lintProc);
    stopProcess(&m_actionProc);
    stopProcess(&m_inspectProc);
    stopProcess(&m_visualEditProc);
}

void Backend::stopProcess(QProcess *proc) {
    if (proc->state() != QProcess::NotRunning) {
        proc->kill();
        proc->waitForFinished(1000);
    }
}

QString Backend::resolveTranscrptBin(const QString &overrideBin) const {
    if (!overrideBin.isEmpty())
        return overrideBin;
    const QString envBin = qEnvironmentVariable("TRANSCRPT_BIN");
    if (!envBin.isEmpty() && QFileInfo::exists(envBin))
        return envBin;
    const QString onPath = QStandardPaths::findExecutable("transcrpt");
    if (!onPath.isEmpty())
        return onPath;
    const QString appDir = QCoreApplication::applicationDirPath();
    const QStringList relCands = {
        appDir + "/../../target/debug/transcrpt",
        appDir + "/../../target/release/transcrpt",
        QDir::homePath() + "/.cargo/bin/transcrpt",
    };
    for (const QString &cand : relCands) {
        if (QFileInfo::exists(cand))
            return QFileInfo(cand).canonicalFilePath();
    }
    return "transcrpt";
}

bool Backend::currentSpecEditable() const {
    return !m_currentSpecPath.isEmpty() && m_currentOrigin != "bundled";
}

void Backend::setTheme(Theme *theme) {
    m_theme = theme;
}

void Backend::setInitialSpec(const QString &specName) {
    m_pendingSelectName = specName;
}

void Backend::setSpecContent(const QString &content) {
    if (m_specContent == content)
        return;
    m_specContent = content;
    emit specContentChanged();
    if (!m_dirty) {
        m_dirty = true;
        emit dirtyChanged();
    }
    m_previewTimer.start();
}

void Backend::setSampleSource(const QString &source) {
    if (m_sampleSource == source)
        return;
    m_sampleSource = source;
    emit sampleSourceChanged();
    m_previewTimer.start();
}

void Backend::setPageIndex(int index) {
    if (m_pageIndex == index)
        return;
    m_pageIndex = index;
    emit pageIndexChanged();
}

void Backend::setBuilderSection(int section) {
    if (m_builderSection == section)
        return;
    m_builderSection = section;
    emit builderSectionChanged();
}

void Backend::setViewMode(int mode) {
    if (m_viewMode == mode)
        return;
    m_viewMode = mode;
    emit viewModeChanged();
    if (mode != 4)
        refreshPreview();
}

void Backend::setHidePrelude(bool hide) {
    if (m_hidePrelude == hide)
        return;
    m_hidePrelude = hide;
    emit hidePreludeChanged();
    if (m_viewMode == 0)
        refreshPreview();
}

void Backend::refreshSpecs(const QString &selectName) {
    if (!selectName.isEmpty())
        m_pendingSelectName = selectName;
    stopProcess(&m_listProc);
    m_listOut.clear();
    m_listProc.start(m_transcrptBin, {"specs", "--json"});
}

void Backend::selectSpec(int index) {
    if (index < 0 || index >= m_specs.size())
        return;
    const QVariantMap row = m_specs.at(index).toMap();
    const QString path = row.value("path").toString();
    const QString prevExt = m_sourceExt;

    m_currentSpecIndex = index;
    m_currentSpecName = row.value("name").toString();
    m_currentSpecPath = path;
    m_currentOrigin = row.value("origin").toString();
    m_sourceExt = row.value("sourceExt").toString();
    m_targetExt = row.value("targetExt").toString();
    m_currentSpecIsDefault = row.value("isDefault").toBool();
    emit currentSpecChanged();

    QFile f(path);
    if (f.open(QIODevice::ReadOnly)) {
        m_specContent = QString::fromUtf8(f.readAll());
        emit specContentChanged();
        m_dirty = false;
        emit dirtyChanged();
        setStatus(tr("Loaded %1").arg(m_currentSpecName));
    } else {
        setStatus(tr("Failed to open spec file"));
    }

    if (m_sampleSource.trimmed().isEmpty() || prevExt != m_sourceExt) {
        m_sampleSource = defaultSampleForSpec(m_currentSpecName, m_sourceExt);
        emit sampleSourceChanged();
    }
    m_runOutput.clear();
    emit runOutputChanged();
    refreshVisualModel();
    refreshPreview();
}

void Backend::selectSpecByName(const QString &name) {
    for (int i = 0; i < m_specs.size(); ++i) {
        if (m_specs.at(i).toMap().value("name").toString() == name) {
            selectSpec(i);
            return;
        }
    }
}

void Backend::saveSpec() {
    if (m_currentSpecPath.isEmpty())
        return;
    if (!currentSpecEditable()) {
        setStatus(tr("Bundled specs are read-only — clone it first to edit"));
        return;
    }
    QSaveFile out(m_currentSpecPath);
    out.setDirectWriteFallback(false);
    if (!out.open(QIODevice::WriteOnly)) {
        setStatus(tr("Could not open spec for writing"));
        return;
    }
    out.write(m_specContent.toUtf8());
    if (!out.commit()) {
        setStatus(tr("Failed to save spec cleanly"));
        return;
    }
    m_dirty = false;
    emit dirtyChanged();
    setStatus(tr("Saved %1").arg(m_currentSpecName));
    refreshVisualModel();
    refreshPreview();
}

QString Backend::userSpecsDir() const {
    const QString xdg = qEnvironmentVariable("XDG_CONFIG_HOME");
    const QString base = xdg.isEmpty() ? (QDir::homePath() + "/.config") : xdg;
    return base + "/transcrpt/specs";
}

QString Backend::starterSpecText(const QString &name, const QString &fromExt, const QString &toExt,
                                 const QString &blocks, const QString &target) const {
    const QString normFrom = fromExt.startsWith('.') ? fromExt : ("." + fromExt);
    const QString normTo = toExt.startsWith('.') ? toExt : ("." + toExt);
    return QString(
               "[language]\n"
               "name = \"%1\"\n"
               "version = \"0.1.0\"\n"
               "from = \"%2\"\n"
               "to = \"%3\"\n"
               "blocks = \"%4\"\n"
               "comments = \"#\"\n"
               "target = \"%5\"\n"
               "description = \"Custom language '%1'\"\n\n"
               "[precedence]\n"
               "1 = \"== !=\"\n"
               "2 = \"+ -\"\n"
               "3 = \"* /\"\n\n"
               "[operators]\n"
               "\"+\"  = \"($a + $b)\"\n"
               "\"-\"  = \"($a - $b)\"\n"
               "\"*\"  = \"($a * $b)\"\n"
               "\"/\"  = \"($a / $b)\"\n"
               "\"==\" = \"($a == $b)\"\n"
               "\"!=\" = \"($a != $b)\"\n\n"
               "[syntax]\n"
               "print_stmt = 'print($args:expr,*) => println!(\"{{ args | map(\"{:?}\") | join(\" \") }}\", $args);'\n"
               "let_stmt = [\n"
               "  { when = \"new $name\", define = \"name\", rule = \"let $name:ident = $value => let mut $name = $value;\" },\n"
               "  { rule = \"let $name:ident = $value => $name = $value;\" },\n"
               "]\n")
        .arg(name, normFrom, normTo, blocks, target);
}

void Backend::createNewSpec(const QString &name, const QString &fromExt, const QString &toExt,
                            const QString &blocks, const QString &target) {
    const QString clean = name.trimmed();
    if (clean.isEmpty()) {
        setStatus(tr("Spec name cannot be empty"));
        return;
    }
    const QString dirPath = userSpecsDir();
    QDir().mkpath(dirPath);
    const QString dest = dirPath + "/" + clean + ".toml";
    if (QFileInfo::exists(dest)) {
        setStatus(tr("Spec already exists: %1").arg(clean));
        return;
    }
    QSaveFile file(dest);
    file.setDirectWriteFallback(false);
    if (!file.open(QIODevice::WriteOnly)) {
        setStatus(tr("Could not create spec file"));
        return;
    }
    file.write(starterSpecText(clean, fromExt, toExt, blocks, target).toUtf8());
    if (!file.commit()) {
        setStatus(tr("Failed to write new spec"));
        return;
    }
    setStatus(tr("Created spec %1").arg(clean));
    refreshSpecs(clean);
}

void Backend::cloneCurrentSpec(const QString &newName) {
    const QString clean = newName.trimmed();
    if (clean.isEmpty() || m_currentSpecName.isEmpty())
        return;
    stopProcess(&m_actionProc);
    m_actionOut.clear();
    m_actionErr.clear();
    m_actionKind = "clone";
    m_actionArg = clean;
    setBusy(true);
    m_actionProc.start(m_transcrptBin, {"spec", "clone", m_currentSpecName, clean});
}

void Backend::useCurrentSpecAsDefault() {
    if (m_currentSpecName.isEmpty())
        return;
    stopProcess(&m_actionProc);
    m_actionOut.clear();
    m_actionErr.clear();
    m_actionKind = "use";
    setBusy(true);
    m_actionProc.start(m_transcrptBin, {"spec", "use", m_currentSpecName});
}

void Backend::fixCurrentSpec() {
    bool ok = false;
    const QString specPath = prepareTempSpecFile(&ok);
    if (!ok)
        return;
    const QString fixedOut = m_tempDir.path() + "/fixed_spec.toml";
    QFile::remove(fixedOut);
    stopProcess(&m_actionProc);
    m_actionOut.clear();
    m_actionErr.clear();
    m_actionKind = "fix";
    m_actionTempOut = fixedOut;
    setBusy(true);
    m_actionProc.start(m_transcrptBin, {"fix", specPath, "-o", fixedOut});
}

void Backend::runProgram() {
    if (m_currentSpecName.isEmpty() && m_specContent.trimmed().isEmpty())
        return;
    bool ok = false;
    const QString specFile = m_dirty ? prepareTempSpecFile(&ok) : m_currentSpecPath;
    if (m_dirty && !ok)
        return;
    const QString srcFile = prepareTempSourceFile();
    if (srcFile.isEmpty())
        return;
    stopProcess(&m_actionProc);
    m_actionOut.clear();
    m_actionErr.clear();
    m_actionKind = "run";
    setBusy(true);
    setStatus(tr("Running %1...").arg(m_currentSpecName));
    m_actionProc.start(m_transcrptBin, {"run", specFile, srcFile});
}

void Backend::runSpecTests() {
    if (m_currentSpecName.isEmpty() && m_specContent.trimmed().isEmpty())
        return;
    bool ok = false;
    const QString specFile = m_dirty ? prepareTempSpecFile(&ok) : m_currentSpecPath;
    if (specFile.isEmpty() || (m_dirty && !ok))
        return;
    stopProcess(&m_actionProc);
    m_actionOut.clear();
    m_actionErr.clear();
    m_actionKind = "test";
    setBusy(true);
    setStatus(tr("Running tests for %1...").arg(m_currentSpecName));
    m_actionProc.start(m_transcrptBin, {"test", specFile});
}

void Backend::attachHighlighter(QQuickTextDocument *doc, const QString &mode) {
    if (!doc || !doc->textDocument())
        return;
    new CodeHighlighter(doc->textDocument(), mode, m_theme);
}

void Backend::openDocs() {
    QProcess::startDetached(m_transcrptBin, {"docs"});
}

void Backend::refreshVisualModel() {
    if (m_specContent.trimmed().isEmpty())
        return;
    bool ok = false;
    const QString specFile = m_dirty ? prepareTempSpecFile(&ok) : m_currentSpecPath;
    if (specFile.isEmpty() || (m_dirty && !ok))
        return;
    stopProcess(&m_inspectProc);
    m_inspectOut.clear();
    m_inspectProc.start(m_transcrptBin, {"spec", "inspect", specFile});
}

void Backend::sendVisualEdit(const QJsonObject &req, const QString &doneMsg) {
    if (!currentSpecEditable()) {
        setStatus(tr("Bundled specs are read-only — clone it first to edit"));
        return;
    }
    stopProcess(&m_visualEditProc);
    m_visualOut.clear();
    m_visualErr.clear();
    m_visualDoneMsg = doneMsg;
    QJsonObject full = req;
    full["toml"] = m_specContent;
    m_visualEditProc.start(m_transcrptBin, {"spec", "edit-visual"});
    m_visualEditProc.write(QJsonDocument(full).toJson(QJsonDocument::Compact));
    m_visualEditProc.closeWriteChannel();
}

void Backend::updateLanguageInfo(const QString &name, const QString &fromExt, const QString &toExt,
                                 const QString &blocks, const QString &comments,
                                 const QString &target, const QString &description) {
    QJsonObject req;
    req["op"] = "set_language";
    req["name"] = name;
    req["from"] = fromExt;
    req["to"] = toExt;
    req["blocks"] = blocks;
    req["comments"] = comments;
    req["target"] = target;
    req["description"] = description;
    sendVisualEdit(req, tr("Updated language settings"));
}

void Backend::upsertSyntaxRule(const QString &name, const QString &source, const QString &target,
                               bool helper, bool hoist) {
    QJsonObject req;
    req["op"] = "upsert_syntax";
    req["name"] = name;
    req["source"] = source;
    req["target"] = target;
    req["helper"] = helper;
    req["hoist"] = hoist;
    sendVisualEdit(req, tr("Updated syntax rule %1").arg(name));
}

void Backend::removeSyntaxRule(const QString &name) {
    QJsonObject req;
    req["op"] = "remove_syntax";
    req["name"] = name;
    sendVisualEdit(req, tr("Removed syntax rule %1").arg(name));
}

void Backend::moveSyntaxRule(const QString &name, const QString &direction) {
    QJsonObject req;
    req["op"] = "move_syntax";
    req["name"] = name;
    req["direction"] = direction;
    sendVisualEdit(req, tr("Reordered syntax rule %1").arg(name));
}

void Backend::upsertExpressionRule(const QString &name, const QString &source, const QString &target) {
    QJsonObject req;
    req["op"] = "upsert_expression";
    req["name"] = name;
    req["source"] = source;
    req["target"] = target;
    sendVisualEdit(req, tr("Updated expression rule %1").arg(name));
}

void Backend::removeExpressionRule(const QString &name) {
    QJsonObject req;
    req["op"] = "remove_expression";
    req["name"] = name;
    sendVisualEdit(req, tr("Removed expression rule %1").arg(name));
}

void Backend::upsertTypeMapping(const QString &source, const QString &target) {
    QJsonObject req;
    req["op"] = "upsert_type";
    req["source"] = source;
    req["target"] = target;
    sendVisualEdit(req, tr("Updated type mapping"));
}

void Backend::removeTypeMapping(const QString &source) {
    QJsonObject req;
    req["op"] = "remove_type";
    req["source"] = source;
    sendVisualEdit(req, tr("Removed type mapping"));
}

void Backend::upsertOperatorMapping(const QString &symbol, const QString &templateStr) {
    QJsonObject req;
    req["op"] = "upsert_operator";
    req["symbol"] = symbol;
    req["template"] = templateStr;
    sendVisualEdit(req, tr("Updated operator mapping"));
}

void Backend::removeOperatorMapping(const QString &symbol) {
    QJsonObject req;
    req["op"] = "remove_operator";
    req["symbol"] = symbol;
    sendVisualEdit(req, tr("Removed operator mapping"));
}

void Backend::upsertBuiltinMapping(const QString &name, const QString &templateStr) {
    QJsonObject req;
    req["op"] = "upsert_builtin";
    req["name"] = name;
    req["template"] = templateStr;
    sendVisualEdit(req, tr("Updated builtin mapping"));
}

void Backend::removeBuiltinMapping(const QString &name) {
    QJsonObject req;
    req["op"] = "remove_builtin";
    req["name"] = name;
    sendVisualEdit(req, tr("Removed builtin mapping"));
}

void Backend::upsertMethodMapping(const QString &name, const QString &templateStr) {
    QJsonObject req;
    req["op"] = "upsert_method";
    req["name"] = name;
    req["template"] = templateStr;
    sendVisualEdit(req, tr("Updated method mapping"));
}

void Backend::removeMethodMapping(const QString &name) {
    QJsonObject req;
    req["op"] = "remove_method";
    req["name"] = name;
    sendVisualEdit(req, tr("Removed method mapping"));
}

void Backend::refreshPreview() {
    if (m_specContent.trimmed().isEmpty())
        return;
    startLintCountProcess();
    if (m_dirty)
        refreshVisualModel();
    if (m_viewMode == 4)
        return;
    startPreviewProcess();
}

void Backend::startLintCountProcess() {
    bool ok = false;
    const QString specFile = m_dirty ? prepareTempSpecFile(&ok) : m_currentSpecPath;
    if (specFile.isEmpty() || (m_dirty && !ok))
        return;
    stopProcess(&m_lintProc);
    m_lintOut.clear();
    m_lintErr.clear();
    m_lintProc.start(m_transcrptBin, {"lint", specFile});
}

void Backend::startPreviewProcess() {
    bool ok = false;
    const QString specFile = m_dirty ? prepareTempSpecFile(&ok) : m_currentSpecPath;
    if (specFile.isEmpty() || (m_dirty && !ok))
        return;
    stopProcess(&m_previewProc);
    m_previewOut.clear();
    m_previewErr.clear();

    if (m_viewMode == 3) {
        m_previewProc.start(m_transcrptBin, {"lint", specFile});
        return;
    }
    const QString srcFile = prepareTempSourceFile();
    if (srcFile.isEmpty())
        return;
    if (m_viewMode == 0 && m_hidePrelude) {
        m_previewProc.start(m_transcrptBin, {"emit", "--no-prelude", specFile, srcFile});
    } else {
        const QString cmd = m_viewMode == 1 ? "ast" : (m_viewMode == 2 ? "tokens" : "emit");
        m_previewProc.start(m_transcrptBin, {cmd, specFile, srcFile});
    }
}

QString Backend::prepareTempSpecFile(bool *ok) {
    if (!m_tempDir.isValid()) {
        if (ok) *ok = false;
        return {};
    }
    QString text = m_specContent;
    if (!m_currentSpecPath.isEmpty()) {
        const QString specDir = QFileInfo(m_currentSpecPath).absolutePath();
        // Preserve relative prelude / extends references while editing unsaved specs.
        static const QRegularExpression relRe(
            R"(^(\s*(?:prelude|prelude_file|extends)\s*=\s*")([^/"][^"]*)("))",
            QRegularExpression::MultilineOption);
        text.replace(relRe, "\\1" + specDir + "/\\2\\3");
    }
    const QString path = m_tempDir.path() + "/preview_spec.toml";
    QSaveFile f(path);
    f.setDirectWriteFallback(false);
    if (!f.open(QIODevice::WriteOnly)) {
        if (ok) *ok = false;
        return {};
    }
    f.write(text.toUtf8());
    const bool committed = f.commit();
    if (ok) *ok = committed;
    return path;
}

QString Backend::prepareTempSourceFile() {
    if (!m_tempDir.isValid())
        return {};
    const QString ext = m_sourceExt.isEmpty() ? ".src" : m_sourceExt;
    const QString path = m_tempDir.path() + "/sample" + ext;
    QSaveFile f(path);
    f.setDirectWriteFallback(false);
    if (!f.open(QIODevice::WriteOnly))
        return {};
    f.write(m_sampleSource.toUtf8());
    if (!f.commit())
        return {};
    return path;
}

QString Backend::defaultSampleForSpec(const QString &name, const QString &ext) const {
    if (ext == ".lv" || name == "logic2v") {
        return "circuit HalfAdder(a, b) -> (sum, carry):\n"
               "    table (a, b) -> (sum, carry):\n"
               "        0, 0 -> 0, 0\n"
               "        0, 1 -> 1, 0\n"
               "        1, 0 -> 1, 0\n"
               "        1, 1 -> 0, 1\n\n"
               "test TB:\n"
               "    wire a, b, s, c\n"
               "    connect HalfAdder(a: a, b: b) -> (sum: s, carry: c)\n"
               "    simulate:\n"
               "        a = 1\n"
               "        b = 1\n"
               "        wait 1\n"
               "        assert s == 0 AND c == 1\n"
               "        print(\"sum=%0d carry=%0d\", s, c)\n"
               "        done\n";
    }
    if (name.contains("lisp") || ext == ".lisp") {
        return "(defn add (x y) (+ x y))\n(print (add 20 22))\n";
    }
    if (ext == ".pyrs" || name.startsWith("py")) {
        return "def greet(who: str) -> str:\n"
               "    return \"hello, \" + who\n\n"
               "total: int = 0\n"
               "for i in range(1, 5):\n"
               "    total += i\n"
               "print(greet(\"transcrpt\"), total)\n";
    }
    return "let x = 20\nlet y = x + 22\nprint(y)\n";
}

void Backend::setStatus(const QString &msg) {
    if (m_statusMessage == msg)
        return;
    m_statusMessage = msg;
    emit statusMessageChanged();
}

void Backend::setBusy(bool busy) {
    if (m_busy == busy)
        return;
    m_busy = busy;
    emit busyChanged();
}
