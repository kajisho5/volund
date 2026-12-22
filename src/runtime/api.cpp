#include "runtime/access.hpp"

namespace volund {

void* Setup::take(std::size_t count, std::size_t size) const { return arena_ != nullptr ? arena_->take(count, size) : nullptr; }

}  // namespace volund
