#pragma once

#include <QPointer>
#include <QRegularExpression>
#include <QSyntaxHighlighter>
#include <QTextCharFormat>
#include <QVector>

class Theme;

class CodeHighlighter : public QSyntaxHighlighter {
    Q_OBJECT

public:
    CodeHighlighter(QTextDocument *parent, const QString &mode, Theme *theme);

protected:
    void highlightBlock(const QString &text) override;

private:
    struct Rule {
        QRegularExpression pattern;
        QTextCharFormat format;
    };

    void rebuildRules();
    QColor pickColor(const QString &key, const QColor &darkFallback, const QColor &lightFallback) const;

    QString m_mode;
    QPointer<Theme> m_theme;
    QVector<Rule> m_rules;
};
