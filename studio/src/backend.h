#pragma once

#include <QObject>
#include <QPointer>
#include <QProcess>
#include <QQuickTextDocument>
#include <QTemporaryDir>
#include <QTimer>
#include <QVariantList>
#include <QVariantMap>

class Theme;

class Backend : public QObject {
    Q_OBJECT
    Q_PROPERTY(QVariantList specs READ specs NOTIFY specsChanged)
    Q_PROPERTY(int currentSpecIndex READ currentSpecIndex NOTIFY currentSpecChanged)
    Q_PROPERTY(QString currentSpecName READ currentSpecName NOTIFY currentSpecChanged)
    Q_PROPERTY(QString currentSpecPath READ currentSpecPath NOTIFY currentSpecChanged)
    Q_PROPERTY(QString currentOrigin READ currentOrigin NOTIFY currentSpecChanged)
    Q_PROPERTY(QString sourceExt READ sourceExt NOTIFY currentSpecChanged)
    Q_PROPERTY(QString targetExt READ targetExt NOTIFY currentSpecChanged)
    Q_PROPERTY(bool currentSpecEditable READ currentSpecEditable NOTIFY currentSpecChanged)
    Q_PROPERTY(bool currentSpecIsDefault READ currentSpecIsDefault NOTIFY currentSpecChanged)
    Q_PROPERTY(bool dirty READ dirty NOTIFY dirtyChanged)
    Q_PROPERTY(QString specContent READ specContent WRITE setSpecContent NOTIFY specContentChanged)
    Q_PROPERTY(QString sampleSource READ sampleSource WRITE setSampleSource NOTIFY sampleSourceChanged)
    Q_PROPERTY(int pageIndex READ pageIndex WRITE setPageIndex NOTIFY pageIndexChanged)
    Q_PROPERTY(int builderSection READ builderSection WRITE setBuilderSection NOTIFY builderSectionChanged)
    Q_PROPERTY(int viewMode READ viewMode WRITE setViewMode NOTIFY viewModeChanged)
    Q_PROPERTY(bool hidePrelude READ hidePrelude WRITE setHidePrelude NOTIFY hidePreludeChanged)
    Q_PROPERTY(QString previewOutput READ previewOutput NOTIFY previewOutputChanged)
    Q_PROPERTY(QString runOutput READ runOutput NOTIFY runOutputChanged)
    Q_PROPERTY(int errorCount READ errorCount NOTIFY previewOutputChanged)
    Q_PROPERTY(int warningCount READ warningCount NOTIFY previewOutputChanged)
    Q_PROPERTY(bool busy READ busy NOTIFY busyChanged)
    Q_PROPERTY(QString statusMessage READ statusMessage NOTIFY statusMessageChanged)

    Q_PROPERTY(bool isSugarSpec READ isSugarSpec NOTIFY visualModelChanged)
    Q_PROPERTY(QVariantMap languageInfo READ languageInfo NOTIFY visualModelChanged)
    Q_PROPERTY(QVariantList syntaxRules READ syntaxRules NOTIFY visualModelChanged)
    Q_PROPERTY(QVariantList expressionRules READ expressionRules NOTIFY visualModelChanged)
    Q_PROPERTY(QVariantList operatorMappings READ operatorMappings NOTIFY visualModelChanged)
    Q_PROPERTY(QVariantList typeMappings READ typeMappings NOTIFY visualModelChanged)
    Q_PROPERTY(QVariantList builtinMappings READ builtinMappings NOTIFY visualModelChanged)
    Q_PROPERTY(QVariantList methodMappings READ methodMappings NOTIFY visualModelChanged)

public:
    explicit Backend(const QString &transcrptBin = {}, QObject *parent = nullptr);
    ~Backend() override;

    QVariantList specs() const { return m_specs; }
    int currentSpecIndex() const { return m_currentSpecIndex; }
    QString currentSpecName() const { return m_currentSpecName; }
    QString currentSpecPath() const { return m_currentSpecPath; }
    QString currentOrigin() const { return m_currentOrigin; }
    QString sourceExt() const { return m_sourceExt; }
    QString targetExt() const { return m_targetExt; }
    bool currentSpecEditable() const;
    bool currentSpecIsDefault() const { return m_currentSpecIsDefault; }
    bool dirty() const { return m_dirty; }
    QString specContent() const { return m_specContent; }
    QString sampleSource() const { return m_sampleSource; }
    int pageIndex() const { return m_pageIndex; }
    int builderSection() const { return m_builderSection; }
    int viewMode() const { return m_viewMode; }
    bool hidePrelude() const { return m_hidePrelude; }
    QString previewOutput() const { return m_previewOutput; }
    QString runOutput() const { return m_runOutput; }
    int errorCount() const { return m_errorCount; }
    int warningCount() const { return m_warningCount; }
    bool busy() const { return m_busy; }
    QString statusMessage() const { return m_statusMessage; }

    bool isSugarSpec() const { return m_isSugarSpec; }
    QVariantMap languageInfo() const { return m_languageInfo; }
    QVariantList syntaxRules() const { return m_syntaxRules; }
    QVariantList expressionRules() const { return m_expressionRules; }
    QVariantList operatorMappings() const { return m_operatorMappings; }
    QVariantList typeMappings() const { return m_typeMappings; }
    QVariantList builtinMappings() const { return m_builtinMappings; }
    QVariantList methodMappings() const { return m_methodMappings; }

    void setTheme(Theme *theme);
    void setInitialSpec(const QString &specName);
    void setSpecContent(const QString &content);
    void setSampleSource(const QString &source);
    void setPageIndex(int index);
    void setBuilderSection(int section);
    void setViewMode(int mode);
    void setHidePrelude(bool hide);

    Q_INVOKABLE void refreshSpecs(const QString &selectName = {});
    Q_INVOKABLE void selectSpec(int index);
    Q_INVOKABLE void selectSpecByName(const QString &name);
    Q_INVOKABLE void saveSpec();
    Q_INVOKABLE void createNewSpec(const QString &name, const QString &fromExt,
                                   const QString &toExt, const QString &blocks,
                                   const QString &target);
    Q_INVOKABLE void cloneCurrentSpec(const QString &newName);
    Q_INVOKABLE void useCurrentSpecAsDefault();
    Q_INVOKABLE void fixCurrentSpec();
    Q_INVOKABLE void runProgram();
    Q_INVOKABLE void runSpecTests();
    Q_INVOKABLE void openDocs();
    Q_INVOKABLE void attachHighlighter(QQuickTextDocument *doc, const QString &mode);
    Q_INVOKABLE void refreshPreview();
    Q_INVOKABLE void refreshVisualModel();

    Q_INVOKABLE void updateLanguageInfo(const QString &name, const QString &fromExt,
                                        const QString &toExt, const QString &blocks,
                                        const QString &comments, const QString &target,
                                        const QString &description);
    Q_INVOKABLE void upsertSyntaxRule(const QString &name, const QString &source,
                                      const QString &target, bool helper, bool hoist);
    Q_INVOKABLE void removeSyntaxRule(const QString &name);
    Q_INVOKABLE void moveSyntaxRule(const QString &name, const QString &direction);
    Q_INVOKABLE void upsertExpressionRule(const QString &name, const QString &source,
                                          const QString &target);
    Q_INVOKABLE void removeExpressionRule(const QString &name);
    Q_INVOKABLE void upsertTypeMapping(const QString &source, const QString &target);
    Q_INVOKABLE void removeTypeMapping(const QString &source);
    Q_INVOKABLE void upsertOperatorMapping(const QString &symbol, const QString &templateStr);
    Q_INVOKABLE void removeOperatorMapping(const QString &symbol);
    Q_INVOKABLE void upsertBuiltinMapping(const QString &name, const QString &templateStr);
    Q_INVOKABLE void removeBuiltinMapping(const QString &name);
    Q_INVOKABLE void upsertMethodMapping(const QString &name, const QString &templateStr);
    Q_INVOKABLE void removeMethodMapping(const QString &name);

signals:
    void specsChanged();
    void currentSpecChanged();
    void dirtyChanged();
    void specContentChanged();
    void sampleSourceChanged();
    void pageIndexChanged();
    void builderSectionChanged();
    void viewModeChanged();
    void hidePreludeChanged();
    void previewOutputChanged();
    void runOutputChanged();
    void busyChanged();
    void statusMessageChanged();
    void visualModelChanged();

private:
    QString resolveTranscrptBin(const QString &overrideBin) const;
    QString prepareTempSpecFile(bool *ok = nullptr);
    QString prepareTempSourceFile();
    QString defaultSampleForSpec(const QString &name, const QString &ext) const;
    QString starterSpecText(const QString &name, const QString &fromExt, const QString &toExt,
                            const QString &blocks, const QString &target) const;
    QString userSpecsDir() const;
    void setStatus(const QString &msg);
    void setBusy(bool busy);
    void startPreviewProcess();
    void startLintCountProcess();
    void sendVisualEdit(const QJsonObject &req, const QString &doneMsg);
    void stopProcess(QProcess *proc);

    QString m_transcrptBin;
    QPointer<Theme> m_theme;
    QTemporaryDir m_tempDir;

    QVariantList m_specs;
    QString m_pendingSelectName;
    int m_currentSpecIndex = -1;
    QString m_currentSpecName;
    QString m_currentSpecPath;
    QString m_currentOrigin;
    QString m_sourceExt;
    QString m_targetExt;
    bool m_currentSpecIsDefault = false;

    bool m_dirty = false;
    QString m_specContent;
    QString m_sampleSource;
    int m_pageIndex = 0;      // 0 = Playground, 1 = Language Builder
    int m_builderSection = 0; // 0 = Overview, 1 = Syntax, 2 = Operators, 3 = Types, 4 = Builtins/Methods, 5 = Raw TOML
    int m_viewMode = 0;       // 0 = Emit, 1 = AST, 2 = Tokens, 3 = Lint, 4 = Run Output
    bool m_hidePrelude = true;
    QString m_previewOutput;
    QString m_runOutput;
    int m_errorCount = 0;
    int m_warningCount = 0;
    bool m_busy = false;
    QString m_statusMessage;

    bool m_isSugarSpec = true;
    QVariantMap m_languageInfo;
    QVariantList m_syntaxRules;
    QVariantList m_expressionRules;
    QVariantList m_operatorMappings;
    QVariantList m_typeMappings;
    QVariantList m_builtinMappings;
    QVariantList m_methodMappings;

    QTimer m_previewTimer;
    QProcess m_listProc;
    QProcess m_previewProc;
    QProcess m_lintProc;
    QProcess m_actionProc;
    QProcess m_inspectProc;
    QProcess m_visualEditProc;
    QString m_actionKind;
    QString m_actionArg;
    QString m_actionTempOut;
    QString m_visualDoneMsg;
    QByteArray m_listOut;
    QByteArray m_previewOut;
    QByteArray m_previewErr;
    QByteArray m_lintOut;
    QByteArray m_lintErr;
    QByteArray m_actionOut;
    QByteArray m_actionErr;
    QByteArray m_inspectOut;
    QByteArray m_visualOut;
    QByteArray m_visualErr;
};
