// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

// The registration is kept apart from the visitor, so that linking the static visitor in a board
// driver doesn't pull it in: it would clash with the registration of other visitors.

#include <lib/driver/devicetree/visitors/registration.h>

#include "lib/driver/devicetree/visitors/drivers/reset/reset-visitor.h"

REGISTER_DEVICETREE_VISITOR(reset_dt::ResetVisitor);
