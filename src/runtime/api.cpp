#include "runtime/access.hpp"

namespace volund {

void* Setup::take(std::size_t bytes) const { return arena_ != nullptr ? arena_->take(bytes) : nullptr; }

}  // namespace volund
