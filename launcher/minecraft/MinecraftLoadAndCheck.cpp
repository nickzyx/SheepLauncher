#include "MinecraftLoadAndCheck.h"

#include <utility>

#include "Application.h"
#include "MinecraftInstance.h"
#include "PackProfile.h"
#include "meta/Index.h"

MinecraftLoadAndCheck::MinecraftLoadAndCheck(MinecraftInstance* inst, Net::Mode netmode, bool headlessDemo)
    : m_inst(inst), m_netmode(netmode), m_headlessDemo(headlessDemo)
{}

void MinecraftLoadAndCheck::executeTask()
{
    auto* components = m_inst->getPackProfile();
    if (m_netmode == Net::Mode::Online && m_inst->settings()->get("UseLatestMinecraftVersion").toBool()) {
        const bool onlyRelease = m_inst->settings()->get("UseLatestMinecraftVersionType").toString() == "release";
        if (m_headlessDemo) {
            // Load the catalog asynchronously so other Sheep sessions stay responsive.
            const auto list = APPLICATION->metadataIndex()->get("net.minecraft");
            m_task = list->getLoadTask();
            collectDownloadFailuresFrom(m_task.get());
            connect(
                m_task.get(), &Task::finished, this,
                [this, list, components, onlyRelease] {
                    const auto completed = std::exchange(m_task, Task::Ptr{});
                    if (!completed->wasSuccessful()) {
                        emitFailed(tr("Could not fetch the latest Minecraft version: %1").arg(completed->failReason()));
                        return;
                    }
                    const auto latest = list->getLatest(onlyRelease);
                    if (!latest) {
                        emitFailed(tr("No matching Minecraft version was found."));
                        return;
                    }
                    if (components->storedComponentVersion("net.minecraft") != latest->version()) {
                        components->setComponentVersion("net.minecraft", latest->version(), true);
                    }
                    loadComponents();
                },
                Qt::SingleShotConnection);
            propagateFromOther(m_task.get());
            m_task->start();
            return;
        }
        if (components->updateLatestMinecraft(onlyRelease) && APPLICATION->settings()->get("AutomaticJavaSwitch").toBool() &&
            m_inst->settings()->get("AutomaticJava").toBool() && m_inst->settings()->get("OverrideJavaLocation").toBool()) {
            m_inst->settings()->set("OverrideJavaLocation", false);
            m_inst->settings()->set("JavaPath", "");
        }
    }
    loadComponents();
}

void MinecraftLoadAndCheck::loadComponents()
{
    auto* components = m_inst->getPackProfile();
    // Cached resolution can finish and clear getCurrentTask() inside reload().
    if (auto result = components->reload(m_netmode, &m_task); !result) {
        emitFailed(result.error());
        return;
    }
    if (!m_task || m_task->wasSuccessful()) {
        finishLoad();
        return;
    }
    if (m_task->getState() == State::Failed) {
        emitFailed(m_task->failReason());
        return;
    }
    if (m_task->getState() == State::AbortedByUser) {
        emitAborted();
        return;
    }
    connect(m_task.get(), &Task::succeeded, this, &MinecraftLoadAndCheck::finishLoad);
    collectDownloadFailuresFrom(m_task.get());
    connect(m_task.get(), &Task::failed, this, &MinecraftLoadAndCheck::emitFailed);
    connect(m_task.get(), &Task::aborted, this, &MinecraftLoadAndCheck::emitAborted);
    propagateFromOther(m_task.get());
}

void MinecraftLoadAndCheck::finishLoad()
{
    if (m_headlessDemo && m_inst->getPackProfile()->hasExternalChanges()) {
        emitFailed(tr("The component profile changed during resolution. Please launch again."));
        return;
    }
    if (m_headlessDemo && m_netmode != Net::Mode::Offline && !m_inst->supportsDemo()) {
        emitFailed(tr("This instance's Minecraft version does not support demo mode."));
        return;
    }
    emitSucceeded();
}

bool MinecraftLoadAndCheck::canAbort() const
{
    if (m_headlessDemo) {
        return true;
    }
    if (m_task) {
        return m_task->canAbort();
    }
    return true;
}

bool MinecraftLoadAndCheck::abort()
{
    if (m_headlessDemo && m_task) {
        // Other instances can depend on the same metadata downloads.
        disconnect(m_task.get(), nullptr, this, nullptr);
        m_task.reset();
        emitAborted();
        return true;
    }
    if (m_task && m_task->canAbort()) {
        return m_task->abort();
    }
    return Task::abort();
}
