// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include "Application.h"
#include "net/NetJob.h"
#include "net/RPCSink.h"

namespace Sheep {
// Reuse Prism's URL construction and parsers without optional provider authorization headers.
template <typename T, typename Callback>
void publicModrinthRequest(Net::RPC::Spec<T> spec, QObject* context, Callback callback)
{
    spec.first.options = Net::Request::Option::NoOptions;
    const auto request = Net::Request::makeCustomRequest(spec.first);
    auto sink = std::make_unique<Net::RPC::Sink<T>>(std::move(spec.second));
    const auto* result = sink->result();
    request->setSink(std::move(sink));
    const auto task = makeShared<NetJob>(QObject::tr("Modrinth catalog"), APPLICATION->network());
    task->setAskRetry(false);
    task->addNetAction(request);
    QObject::connect(
        task.get(), &Task::finished, context,
        [task, result, callback = std::move(callback)] mutable {
            if (task->wasSuccessful()) {
                callback(std::move(*result), {});
            } else {
                const auto reason = task->failReason();
                callback(T{}, reason.isEmpty() ? QObject::tr("The Modrinth request did not complete.") : reason);
            }
        },
        Qt::SingleShotConnection);
    task->start();
}

}  // namespace Sheep
