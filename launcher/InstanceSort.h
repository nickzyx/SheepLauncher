/* Copyright 2013-2021 MultiMC Contributors
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

#pragma once

#include <QCollator>
#include <QLocale>

#include "BaseInstance.h"

class InstanceSort {
   public:
    InstanceSort() : m_names(QLocale::system())
    {
        m_names.setNumericMode(true);
        m_names.setCaseSensitivity(Qt::CaseInsensitive);
    }

    bool lessThan(const BaseInstance& left, const BaseInstance& right, const QString& mode) const
    {
        if (mode == "LastLaunch") {
            return left.lastLaunch() > right.lastLaunch();
        }
        if (mode == "Playtime" && left.totalTimePlayed() != right.totalTimePlayed()) {
            return left.totalTimePlayed() > right.totalTimePlayed();
        }
        return m_names.compare(left.name(), right.name()) < 0;
    }

   private:
    QCollator m_names;
};
