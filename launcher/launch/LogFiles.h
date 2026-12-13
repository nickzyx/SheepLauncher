// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <QStringList>
#include <functional>

class QFile;

namespace LogFiles {

QStringList instanceDirectories();
QStringList nameFilters(bool root);
bool matchesName(const QString& name, bool root);

// Reads an already-open file. Return false from the callback to stop early.
QString readBlocks(QFile& file, bool compressed, const std::function<bool(const QByteArray&)>& consume);

}
