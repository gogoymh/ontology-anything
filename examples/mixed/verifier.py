from engine.quotes import locate


def verify(fact, source):
    span = locate(fact.evidence, source)
    return span is not None


def keep_verified(facts, source):
    return [f for f in facts if verify(f, source)]
