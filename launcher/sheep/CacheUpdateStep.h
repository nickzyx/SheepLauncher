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
    CacheUpdateStep(LaunchTask* parent, const Task::Ptr& task) : TaskStepWrapper(parent, task), kind(task->metaObject()) {}

    void executeTask() override
    {
        static QHash<const QMetaObject*, QPointer<CacheUpdateStep>> writers;
        auto* owner = writers.value(kind).data();
        if (owner && owner->isRunning()) {
            setStatus(tr("Waiting for shared game downloads"));
            waiting = connect(owner, &Task::finished, this, &CacheUpdateStep::executeTask, Qt::SingleShotConnection);
            return;
        }
        writers.insert(kind, this);
        TaskStepWrapper::executeTask();
    }

    bool canAbort() const override { return waiting || TaskStepWrapper::canAbort(); }

    bool abort() override
    {
        if (!waiting)
            return TaskStepWrapper::abort();
        disconnect(waiting);
        emitAborted();
        return true;
    }

   private:
    const QMetaObject* kind;
    QMetaObject::Connection waiting;
};

}  // namespace Sheep
