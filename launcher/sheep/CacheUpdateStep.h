// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <QHash>
#include <QPointer>
#include "launch/TaskStepWrapper.h"

namespace Sheep {

// Prism's update tasks inspect the filesystem when they start. Run only one
// writer per kind of cache on the backend's Qt loop. A waiting launch then
// rechecks its own requirements, including after a failed or cancelled download.
class CacheUpdateStep final : public TaskStepWrapper {
   public:
    CacheUpdateStep(LaunchTask* parent, const Task::Ptr& task) : TaskStepWrapper(parent, task), m_kind(task->metaObject()) {}

    void executeTask() override
    {
        static QHash<const QMetaObject*, QPointer<CacheUpdateStep>> s_writers;
        const auto* owner = s_writers.value(m_kind).data();
        if (owner && owner->isRunning()) {
            setStatus(tr("Waiting for shared game downloads"));
            m_waiting = connect(owner, &Task::finished, this, &CacheUpdateStep::executeTask, Qt::SingleShotConnection);
            return;
        }
        s_writers.insert(m_kind, this);
        TaskStepWrapper::executeTask();
    }

    bool canAbort() const override { return static_cast<bool>(m_waiting) || TaskStepWrapper::canAbort(); }

    bool abort() override
    {
        if (!m_waiting) {
            return TaskStepWrapper::abort();
        }
        disconnect(m_waiting);
        emitAborted();
        return true;
    }

   private:
    const QMetaObject* m_kind;
    QMetaObject::Connection m_waiting;
};

}  // namespace Sheep
