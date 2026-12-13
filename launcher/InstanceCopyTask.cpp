#include "InstanceCopyTask.h"
#include <QDebug>
#include <QtConcurrentRun>
#include <memory>
#include "FileSystem.h"
#include "Filter.h"
#include "NullInstance.h"
#include "settings/INISettingsObject.h"
#include "tasks/Task.h"

InstanceCopyTask::InstanceCopyTask(BaseInstance* origInstance, const InstanceCopyPrefs& prefs)
    : m_origInstance(origInstance)
    , m_keepPlaytime(prefs.keepPlaytime)
    , m_useLinks(prefs.useSymLinks)
    , m_useHardLinks(prefs.linkRecursively && prefs.useHardLinks)
    , m_copySaves(prefs.dontLinkSaves && prefs.copySaves)
    , m_linkRecursively(prefs.linkRecursively)
    , m_useClone(prefs.useClone)
{
    QString filters = prefs.getSelectedFiltersAsRegex();
    qDebug() << "CopyFilters:" << filters;

    if (!filters.isEmpty()) {
        // Set regex filter:
        // FIXME: get this from the original instance type...
        QRegularExpression regexp(filters, QRegularExpression::CaseInsensitiveOption);
        m_matcher = Filters::regexp(regexp);
    }
}

void InstanceCopyTask::executeTask()
{
    setStatus(tr("Copying instance %1").arg(m_origInstance->name()));

    m_copyFuture = QtConcurrent::run(QThreadPool::globalInstance(), [this] {
        if (m_useClone) {
            FS::clone folderClone(m_origInstance->instanceRoot(), m_stagingPath);
            folderClone.matcher(m_matcher);

            folderClone(true);
            setProgress(0, folderClone.totalCloned());
            connect(&folderClone, &FS::clone::fileCloned, this,
                    [this](QString src, QString dst) { setProgress(m_progress + 1, m_progressTotal); });
            return folderClone() && folderClone.totalFailed() == 0;
        }
        if (m_useLinks || m_useHardLinks) {
            // Copy instance metadata and protected worlds separately. Linking first
            // would let edits (including the new UUID) reach the original instance.
            QString local = "^(?:instance[.]cfg|mmc-pack[.]json|[.]?minecraft/allowed_symlinks[.]txt)$";
            if (m_copySaves)
                local += "|^[.]?minecraft/saves(?:/|$)";
            auto privateFiles = Filters::regexp(QRegularExpression(local, QRegularExpression::CaseInsensitiveOption));
            FS::copy localCopy(m_origInstance->instanceRoot(), m_stagingPath);
            localCopy.whitelist(true).matcher(privateFiles);
            localCopy(true);
            setProgress(0, localCopy.totalCopied());
            connect(&localCopy, &FS::copy::fileCopied, this, [this](const QString&) { setProgress(m_progress + 1, m_progressTotal); });
            if (!localCopy() || localCopy.totalFailed())
                return false;

            FS::create_link folderLink(m_origInstance->instanceRoot(), m_stagingPath);
            // Keep the game root itself local even for shallow links.
            const int depth = m_linkRecursively ? -1 : 1;
            folderLink.linkRecursively(true).setMaxDepth(depth).useHardLinks(m_useHardLinks);
            folderLink.matcher(m_matcher ? Filters::any({ m_matcher, privateFiles }) : privateFiles);

            folderLink(true);
            setProgress(0, m_progressTotal + folderLink.totalToLink());
            connect(&folderLink, &FS::create_link::fileLinked, this,
                    [this](QString src, QString dst) { setProgress(m_progress + 1, m_progressTotal); });

            if (!folderLink()) {
#if defined Q_OS_WIN32
                if (!m_useHardLinks) {
                    setProgress(0, m_progressTotal);
                    qDebug() << "EXPECTED: Link failure, Windows requires permissions for symlinks";

                    qDebug() << "attempting to run with privelage";

                    return folderLink.runPrivilegedAndWait();
                }
#else
                qDebug() << "Link Failed!" << folderLink.getOSError().value() << folderLink.getOSError().message().c_str();
#endif
                return false;
            }

            return true;
        }
        FS::copy folderCopy(m_origInstance->instanceRoot(), m_stagingPath);
        folderCopy.matcher(m_matcher);

        folderCopy(true);
        setProgress(0, folderCopy.totalCopied());
        connect(&folderCopy, &FS::copy::fileCopied, this, [this]() { setProgress(m_progress + 1, m_progressTotal); });
        return folderCopy() && folderCopy.totalFailed() == 0;
    });
    connect(&m_copyFutureWatcher, &QFutureWatcher<bool>::finished, this, &InstanceCopyTask::copyFinished);
    connect(&m_copyFutureWatcher, &QFutureWatcher<bool>::canceled, this, &InstanceCopyTask::copyAborted);
    m_copyFutureWatcher.setFuture(m_copyFuture);
}

void InstanceCopyTask::copyFinished()
{
    auto successful = m_copyFuture.result();
    if (!successful) {
        emitFailed(tr("Instance folder copy failed."));
        return;
    }

    // FIXME: shouldn't this be able to report errors?
    auto instanceSettings = std::make_unique<INISettingsObject>(FS::PathCombine(m_stagingPath, "instance.cfg"));

    auto inst = std::make_unique<NullInstance>(m_globalSettings, std::move(instanceSettings), m_stagingPath);
    inst->setName(name());
    inst->setIconKey(m_instIcon);
    inst->regenerateUuid();
    inst->setShortcuts({});
    inst->setLinkedInstances({});
    if (!m_keepPlaytime) {
        inst->resetTimePlayed();
    }
    if (m_useLinks) {
        inst->addLinkedInstanceId(m_origInstance->id());
        const auto gameRoot = FS::PathCombine(m_stagingPath, QFileInfo(m_origInstance->gameRoot()).fileName());
        auto allowedSymlinksFile = QFileInfo(FS::PathCombine(gameRoot, "allowed_symlinks.txt"));

        QByteArray allowedSymlinks;
        if (allowedSymlinksFile.exists()) {
            auto res = FS::read(allowedSymlinksFile.filePath());
            if (!res) {
                emitFailed(tr("Could not read the copied symbolic link permissions."));
                return;
            } else {
                allowedSymlinks.append(res.value());
                if (allowedSymlinks.right(1) != "\n") {
                    allowedSymlinks.append("\n");  // we want to be on a new line
                }
            }
        }
        allowedSymlinks.append(m_origInstance->gameRoot().toUtf8());
        allowedSymlinks.append("\n");
        auto res = FS::write(allowedSymlinksFile.filePath(), allowedSymlinks);
        if (!res) {
            emitFailed(tr("Could not save symbolic link permissions for the copy."));
            return;
        }
    }

    emitSucceeded();
}

void InstanceCopyTask::copyAborted()
{
    emitFailed(tr("Instance folder copy has been aborted."));
}

bool InstanceCopyTask::abort()
{
    if (m_copyFutureWatcher.isRunning()) {
        m_copyFutureWatcher.cancel();
        // NOTE: Here we don't do `emitAborted()` because it will be done when `m_copyFutureWatcher` actually cancels, which may not occur
        // immediately.
        return true;
    }
    return false;
}
