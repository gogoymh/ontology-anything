#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Build datasets/domains: a small, hand-written gold benchmark for user-schema extraction.

Five domains (contracts, orders, papers, medical, meetings), each with the schema a real
user of that domain would write and six fictional documents (one in Korean). Every
document and every fact below was written for this project; names, companies, patients
and events are invented.

Gold rules (checked by the assertions in `check_doc`):
  * Entities are exhaustive under the schema's own descriptions: every instance of a
    schema type the text names is listed. `name` and every alias occur verbatim.
  * Relations are the facts the text states explicitly, in the schema's direction.
    Implied facts are left out, and sentences that would make a fact debatable were
    rewritten instead of being labelled.
  * Offsets are character offsets (Python str indices), computed here, never by hand.
    An entity's evidence is its first mention that is not part of another entity's
    mention; a relation's evidence covers the sentence(s) that state it and must
    mention both endpoints, except for relations marked SELF (the text says "we",
    "this paper" or "I" for the document's own paper or author).

Usage: python3 scripts/build_domain_bench.py
"""
import json
import os
import sys

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "datasets", "domains")
SELF = "self"  # relation flag: an endpoint is referred to as we / this paper / I
SEP = " … "  # evidence written as "start … end" spans from start to the end of end

MIN_CHARS, MAX_CHARS = 900, 2200
MIN_ENTS, MAX_ENTS = 8, 18
MIN_RELS, MAX_RELS = 6, 16


def prop(ty, enum=None, desc=None):
    p = {"type": ty}
    if enum:
        p["enum_values"] = enum
    if desc:
        p["description"] = desc
    return p


def etype(name, description, **props):
    properties = {"name": {"type": "string", "required": True}}
    properties.update(props)
    return {"name": name, "description": description, "properties": properties, "keys": ["name"]}


def rtype(name, source, target, description):
    return {"name": name, "source": source, "target": target, "description": description}


DOMAINS = {}


# ---------------------------------------------------------------------------------------
# contracts
# ---------------------------------------------------------------------------------------

DOMAINS["contracts"] = {
    "schema": {
        "entity_types": [
            etype("Contract", "A named agreement, contract, lease, deed, amendment or addendum",
                  effective_date=prop("date"), contract_value=prop("number")),
            etype("Party", "A company, agency or other organization named in the text, such as a contracting party, guarantor or reseller",
                  party_role=prop("string", ["client", "vendor", "licensor", "licensee", "landlord", "tenant", "guarantor", "other"])),
            etype("Person", "A named individual, such as a signatory, officer, lawyer or notice contact",
                  title=prop("string")),
            etype("Clause", "A numbered section or clause, named by its number and heading as written, e.g. 'Section 9 Termination'",
                  section_number=prop("string")),
            etype("Place", "A named city, state, region or country",
                  country_code=prop("string")),
        ],
        "relation_types": [
            rtype("PARTY_TO", "Party", "Contract", "Party is a contracting party to (or guarantor under) Contract"),
            rtype("SIGNED", "Person", "Contract", "Person signed or executed Contract"),
            rtype("REPRESENTS", "Person", "Party", "Person is an officer, employee, signatory or notice contact of Party"),
            rtype("HAS_CLAUSE", "Contract", "Clause", "Contract contains Clause"),
            rtype("GOVERNED_BY", "Contract", "Place", "Contract is governed by the law of Place"),
            rtype("LOCATED_IN", "Party", "Place", "Party is headquartered, registered or based in Place"),
            rtype("AMENDS", "Contract", "Contract", "Contract amends, renews or supplements an earlier Contract"),
        ],
    },
    "docs": [
        {
            "n": 1, "ext": "txt",
            "text": """\
MASTER SERVICES AGREEMENT - EXECUTION SUMMARY

This Master Services Agreement (the "Agreement") takes effect on March 3, 2026. The parties to the Agreement are Halvorsen Logistics AS, which is registered in Oslo, and Brightwater Data Inc., which is headquartered in Austin. Halvorsen Logistics AS is the client and Brightwater Data Inc. ("Brightwater") is the service provider.

The Agreement contains the following operative sections: Section 2 Scope of Services, Section 5 Fees and Payment, and Section 9 Termination. Section 2 Scope of Services covers hosting and maintenance of the route-planning platform for 36 months. Section 5 Fees and Payment sets a monthly fee of USD 48,000, payable within 30 days of invoice. Section 9 Termination lets either party end the Agreement on 90 days' written notice.

The Agreement is governed by the laws of New York.

The Data Processing Addendum, dated the same day, supplements the Agreement. It sets out how Brightwater may handle shipment and driver data on behalf of the client.

Signatures
The Agreement was signed by Ingrid Solberg, Chief Operating Officer of Halvorsen Logistics AS, and by Marcus Feld, General Counsel of Brightwater Data Inc.

Notice contacts
Halvorsen Logistics AS: Petter Aas, Procurement Lead
Brightwater Data Inc.: Dana Whitcombe, Contracts Manager
""",
            "entities": [
                ("Contract", "Master Services Agreement", ["Agreement"]),
                ("Contract", "Data Processing Addendum", []),
                ("Party", "Halvorsen Logistics AS", []),
                ("Party", "Brightwater Data Inc.", ["Brightwater"]),
                ("Place", "Oslo", []),
                ("Place", "Austin", []),
                ("Place", "New York", []),
                ("Clause", "Section 2 Scope of Services", []),
                ("Clause", "Section 5 Fees and Payment", []),
                ("Clause", "Section 9 Termination", []),
                ("Person", "Ingrid Solberg", []),
                ("Person", "Marcus Feld", []),
                ("Person", "Petter Aas", []),
                ("Person", "Dana Whitcombe", []),
            ],
            "relations": [
                ("PARTY_TO", "Halvorsen Logistics AS", "Master Services Agreement", "The parties to the Agreement are … headquartered in Austin."),
                ("PARTY_TO", "Brightwater Data Inc.", "Master Services Agreement", "The parties to the Agreement are … headquartered in Austin."),
                ("LOCATED_IN", "Halvorsen Logistics AS", "Oslo", "The parties to the Agreement are … headquartered in Austin."),
                ("LOCATED_IN", "Brightwater Data Inc.", "Austin", "The parties to the Agreement are … headquartered in Austin."),
                ("HAS_CLAUSE", "Master Services Agreement", "Section 2 Scope of Services", "The Agreement contains the following … Section 9 Termination."),
                ("HAS_CLAUSE", "Master Services Agreement", "Section 5 Fees and Payment", "The Agreement contains the following … Section 9 Termination."),
                ("HAS_CLAUSE", "Master Services Agreement", "Section 9 Termination", "The Agreement contains the following … Section 9 Termination."),
                ("GOVERNED_BY", "Master Services Agreement", "New York", "The Agreement is governed by the laws of New York."),
                ("AMENDS", "Data Processing Addendum", "Master Services Agreement", "The Data Processing Addendum, dated the same day, supplements the Agreement."),
                ("SIGNED", "Ingrid Solberg", "Master Services Agreement", "The Agreement was signed by … General Counsel of Brightwater Data Inc."),
                ("SIGNED", "Marcus Feld", "Master Services Agreement", "The Agreement was signed by … General Counsel of Brightwater Data Inc."),
                ("REPRESENTS", "Ingrid Solberg", "Halvorsen Logistics AS", "The Agreement was signed by … General Counsel of Brightwater Data Inc."),
                ("REPRESENTS", "Marcus Feld", "Brightwater Data Inc.", "The Agreement was signed by … General Counsel of Brightwater Data Inc."),
                ("REPRESENTS", "Petter Aas", "Halvorsen Logistics AS", "Halvorsen Logistics AS: Petter Aas, Procurement Lead"),
                ("REPRESENTS", "Dana Whitcombe", "Brightwater Data Inc.", "Brightwater Data Inc.: Dana Whitcombe, Contracts Manager"),
            ],
        },
        {
            "n": 2, "ext": "md",
            "text": """\
# Lease Abstract: Unit 4B

| Field | Value |
|---|---|
| Document | Commercial Lease Agreement |
| Landlord | Kestrel Yard Holdings LLC |
| Tenant | Pallas Robotics Ltd |
| Premises city | Leeds |
| Effective date | 2026-06-01 |
| Term | 60 months |

## Summary

Kestrel Yard Holdings LLC leases Unit 4B to Pallas Robotics Ltd under the Commercial Lease Agreement. Kestrel Yard Holdings LLC is based in Manchester, while Pallas Robotics Ltd has its registered office in Leeds. The Commercial Lease Agreement is governed by the laws of England.

Key clauses of the Commercial Lease Agreement are Clause 7 Rent Review and Clause 18 Break Option. Under Clause 7 Rent Review, the rent is reviewed every two years against the retail price index and can only go up. Clause 18 Break Option lets the tenant leave after month 36 if it gives six months' notice and has no rent arrears.

## Guarantee

Pallas Group plc is the guarantor and a party to the Deed of Guarantee. The Deed of Guarantee was signed by Oliver Brandt, a director of Pallas Group plc. It supplements the Commercial Lease Agreement and ends when the lease term ends.

## Execution

The Commercial Lease Agreement was executed by Harriet Quayle for the landlord and by Samir Nadeem for the tenant. Harriet Quayle is the asset manager of Kestrel Yard Holdings LLC; Samir Nadeem is the finance director of Pallas Robotics Ltd.
""",
            "entities": [
                ("Contract", "Commercial Lease Agreement", []),
                ("Contract", "Deed of Guarantee", []),
                ("Party", "Kestrel Yard Holdings LLC", []),
                ("Party", "Pallas Robotics Ltd", []),
                ("Party", "Pallas Group plc", []),
                ("Place", "Leeds", []),
                ("Place", "Manchester", []),
                ("Place", "England", []),
                ("Clause", "Clause 7 Rent Review", []),
                ("Clause", "Clause 18 Break Option", []),
                ("Person", "Oliver Brandt", []),
                ("Person", "Harriet Quayle", []),
                ("Person", "Samir Nadeem", []),
            ],
            "relations": [
                ("PARTY_TO", "Kestrel Yard Holdings LLC", "Commercial Lease Agreement", "Kestrel Yard Holdings LLC leases Unit 4B to Pallas Robotics Ltd under the Commercial Lease Agreement."),
                ("PARTY_TO", "Pallas Robotics Ltd", "Commercial Lease Agreement", "Kestrel Yard Holdings LLC leases Unit 4B to Pallas Robotics Ltd under the Commercial Lease Agreement."),
                ("LOCATED_IN", "Kestrel Yard Holdings LLC", "Manchester", "Kestrel Yard Holdings LLC is based in Manchester, while … registered office in Leeds."),
                ("LOCATED_IN", "Pallas Robotics Ltd", "Leeds", "Kestrel Yard Holdings LLC is based in Manchester, while … registered office in Leeds."),
                ("GOVERNED_BY", "Commercial Lease Agreement", "England", "The Commercial Lease Agreement is governed by the laws of England."),
                ("HAS_CLAUSE", "Commercial Lease Agreement", "Clause 7 Rent Review", "Key clauses of the Commercial Lease Agreement are Clause 7 Rent Review and Clause 18 Break Option."),
                ("HAS_CLAUSE", "Commercial Lease Agreement", "Clause 18 Break Option", "Key clauses of the Commercial Lease Agreement are Clause 7 Rent Review and Clause 18 Break Option."),
                ("PARTY_TO", "Pallas Group plc", "Deed of Guarantee", "Pallas Group plc is the guarantor and a party to the Deed of Guarantee."),
                ("SIGNED", "Oliver Brandt", "Deed of Guarantee", "The Deed of Guarantee was signed by Oliver Brandt, a director of Pallas Group plc."),
                ("REPRESENTS", "Oliver Brandt", "Pallas Group plc", "The Deed of Guarantee was signed by Oliver Brandt, a director of Pallas Group plc."),
                ("AMENDS", "Deed of Guarantee", "Commercial Lease Agreement", "The Deed of Guarantee was signed by … when the lease term ends."),
                ("SIGNED", "Harriet Quayle", "Commercial Lease Agreement", "The Commercial Lease Agreement was executed by … for the tenant."),
                ("SIGNED", "Samir Nadeem", "Commercial Lease Agreement", "The Commercial Lease Agreement was executed by … for the tenant."),
                ("REPRESENTS", "Harriet Quayle", "Kestrel Yard Holdings LLC", "Harriet Quayle is the asset manager of … finance director of Pallas Robotics Ltd."),
                ("REPRESENTS", "Samir Nadeem", "Pallas Robotics Ltd", "Harriet Quayle is the asset manager of … finance director of Pallas Robotics Ltd."),
            ],
        },
        {
            "n": 3, "ext": "txt",
            "text": """\
SOFTWARE LICENSE - AMENDMENT NOTE
Prepared by the legal team of Corvane Health GmbH

Background. The Enterprise License Agreement was concluded between Tessaline Software Corp., based in Toronto, and Corvane Health GmbH on 14 January 2025. Under it, Corvane may deploy the imaging suite on up to 400 workstations. The Enterprise License Agreement is governed by the laws of Ontario.

Amendment. Amendment No. 1 amends the Enterprise License Agreement with effect from 1 September 2026. The parties to Amendment No. 1 are Corvane Health GmbH and Tessaline Software Corp. Amendment No. 1 was signed by Lukas Brenner on behalf of Corvane Health GmbH and by Aisha Rahman on behalf of Tessaline Software Corp. It raises the workstation cap to 650 and replaces Section 3.1 License Grant and Section 11 Limitation of Liability of the Enterprise License Agreement in full.

Effect of the changes. The new Section 3.1 License Grant also allows use by contractors working on Corvane premises. The liability cap in Section 11 Limitation of Liability moves from twelve to eighteen months of fees, which our insurers have accepted. No other section changes.

Reseller. Medivo Systems AG, a reseller based in Zurich, is not a party to either document; it only invoices the annual fee and has no audit rights.

Open points. The procurement team asks whether the higher workstation cap needs a new purchase order before the September rollout.
""",
            "entities": [
                ("Contract", "Enterprise License Agreement", []),
                ("Contract", "Amendment No. 1", []),
                ("Party", "Corvane Health GmbH", ["Corvane"]),
                ("Party", "Tessaline Software Corp.", []),
                ("Party", "Medivo Systems AG", []),
                ("Place", "Toronto", []),
                ("Place", "Ontario", []),
                ("Place", "Zurich", []),
                ("Clause", "Section 3.1 License Grant", []),
                ("Clause", "Section 11 Limitation of Liability", []),
                ("Person", "Lukas Brenner", []),
                ("Person", "Aisha Rahman", []),
            ],
            "relations": [
                ("PARTY_TO", "Tessaline Software Corp.", "Enterprise License Agreement", "The Enterprise License Agreement was concluded between … on 14 January 2025."),
                ("PARTY_TO", "Corvane Health GmbH", "Enterprise License Agreement", "The Enterprise License Agreement was concluded between … on 14 January 2025."),
                ("LOCATED_IN", "Tessaline Software Corp.", "Toronto", "The Enterprise License Agreement was concluded between … on 14 January 2025."),
                ("GOVERNED_BY", "Enterprise License Agreement", "Ontario", "The Enterprise License Agreement is governed by the laws of Ontario."),
                ("AMENDS", "Amendment No. 1", "Enterprise License Agreement", "Amendment No. 1 amends the Enterprise License Agreement with effect from 1 September 2026."),
                ("PARTY_TO", "Corvane Health GmbH", "Amendment No. 1", "The parties to Amendment No. 1 are Corvane Health GmbH and Tessaline Software Corp."),
                ("PARTY_TO", "Tessaline Software Corp.", "Amendment No. 1", "The parties to Amendment No. 1 are Corvane Health GmbH and Tessaline Software Corp."),
                ("SIGNED", "Lukas Brenner", "Amendment No. 1", "Amendment No. 1 was signed by Lukas Brenner … on behalf of Tessaline Software Corp."),
                ("SIGNED", "Aisha Rahman", "Amendment No. 1", "Amendment No. 1 was signed by Lukas Brenner … on behalf of Tessaline Software Corp."),
                ("REPRESENTS", "Lukas Brenner", "Corvane Health GmbH", "Amendment No. 1 was signed by Lukas Brenner … on behalf of Tessaline Software Corp."),
                ("REPRESENTS", "Aisha Rahman", "Tessaline Software Corp.", "Amendment No. 1 was signed by Lukas Brenner … on behalf of Tessaline Software Corp."),
                ("HAS_CLAUSE", "Enterprise License Agreement", "Section 3.1 License Grant", "It raises the workstation cap to 650 … of the Enterprise License Agreement in full."),
                ("HAS_CLAUSE", "Enterprise License Agreement", "Section 11 Limitation of Liability", "It raises the workstation cap to 650 … of the Enterprise License Agreement in full."),
                ("LOCATED_IN", "Medivo Systems AG", "Zurich", "Medivo Systems AG, a reseller based in Zurich, … no audit rights."),
            ],
        },
        {
            "n": 4, "ext": "txt",
            "text": """\
비밀유지계약서 검토 메모

검토 대상: 상호 비밀유지계약
작성: 법무팀 한지수 변호사

1. 개요
상호 비밀유지계약은 2026년 4월 7일 주식회사 누리바이오와 한빛데이터 주식회사 사이에 체결되었다. 이 계약의 준거법은 대한민국 법이다. 주식회사 누리바이오(이하 "누리바이오")는 대전에 본사를 두고 있으며, 한빛데이터 주식회사(이하 "한빛데이터")는 성남에 본사를 두고 있다. 두 회사는 신약 후보 물질의 임상 데이터를 공동으로 분석하기 위해 이 계약을 맺었다.

2. 주요 조항
상호 비밀유지계약에는 제3조 비밀정보의 정의, 제6조 계약기간, 제9조 손해배상이 포함되어 있다. 제6조 계약기간에 따르면 계약기간은 체결일로부터 3년이며, 만료 후에도 비밀유지 의무는 2년간 유지된다. 제9조 손해배상은 위반한 당사자가 상대방의 실제 손해액을 배상하도록 정한다.

3. 서명
상호 비밀유지계약은 누리바이오의 대표이사 박서연과 한빛데이터의 최고기술책임자 이도윤이 서명하였다.

4. 후속 계약
공동연구 협약서는 상호 비밀유지계약을 보완하는 계약으로, 2026년 6월 체결을 목표로 협의 중이다. 협약서에는 연구 성과의 귀속과 논문 발표 절차가 담길 예정이다.

5. 실무 담당자
- 누리바이오: 정하늘 연구기획팀장
- 한빛데이터: 오세훈 사업개발 매니저

6. 검토 의견
현재 조항으로 공동 분석을 시작하는 데 문제가 없다. 다만 데이터 반출 절차를 공동연구 협약서에서 구체적으로 정할 것을 권고한다.

7. 기타 확인 사항
계약서 원본은 양사가 1부씩 보관하며, 전자 서명본도 같은 효력을 가진다. 비밀정보를 받은 당사자는 계약이 끝나면 30일 안에 자료를 반환하거나 폐기하고, 그 사실을 서면으로 알려야 한다. 연구원 교육 자료에 비밀정보 취급 기준을 넣는 일정은 아직 정해지지 않았으므로, 다음 분기 안에 확정할 것을 제안한다. 외부 자문위원에게 자료를 보여 줄 때는 사전에 서면 동의를 받아야 한다는 점도 실무진에게 다시 안내할 필요가 있다.
""",
            "entities": [
                ("Contract", "상호 비밀유지계약", []),
                ("Contract", "공동연구 협약서", []),
                ("Party", "주식회사 누리바이오", ["누리바이오"]),
                ("Party", "한빛데이터 주식회사", ["한빛데이터"]),
                ("Place", "대전", []),
                ("Place", "성남", []),
                ("Place", "대한민국", []),
                ("Clause", "제3조 비밀정보의 정의", []),
                ("Clause", "제6조 계약기간", []),
                ("Clause", "제9조 손해배상", []),
                ("Person", "한지수", []),
                ("Person", "박서연", []),
                ("Person", "이도윤", []),
                ("Person", "정하늘", []),
                ("Person", "오세훈", []),
            ],
            "relations": [
                ("PARTY_TO", "주식회사 누리바이오", "상호 비밀유지계약", "상호 비밀유지계약은 2026년 4월 7일 … 사이에 체결되었다."),
                ("PARTY_TO", "한빛데이터 주식회사", "상호 비밀유지계약", "상호 비밀유지계약은 2026년 4월 7일 … 사이에 체결되었다."),
                ("GOVERNED_BY", "상호 비밀유지계약", "대한민국", "상호 비밀유지계약은 2026년 4월 7일 … 준거법은 대한민국 법이다."),
                ("LOCATED_IN", "주식회사 누리바이오", "대전", "주식회사 누리바이오(이하 \"누리바이오\")는 … 성남에 본사를 두고 있다."),
                ("LOCATED_IN", "한빛데이터 주식회사", "성남", "주식회사 누리바이오(이하 \"누리바이오\")는 … 성남에 본사를 두고 있다."),
                ("HAS_CLAUSE", "상호 비밀유지계약", "제3조 비밀정보의 정의", "상호 비밀유지계약에는 제3조 … 포함되어 있다."),
                ("HAS_CLAUSE", "상호 비밀유지계약", "제6조 계약기간", "상호 비밀유지계약에는 제3조 … 포함되어 있다."),
                ("HAS_CLAUSE", "상호 비밀유지계약", "제9조 손해배상", "상호 비밀유지계약에는 제3조 … 포함되어 있다."),
                ("SIGNED", "박서연", "상호 비밀유지계약", "상호 비밀유지계약은 누리바이오의 대표이사 박서연과 … 서명하였다."),
                ("SIGNED", "이도윤", "상호 비밀유지계약", "상호 비밀유지계약은 누리바이오의 대표이사 박서연과 … 서명하였다."),
                ("REPRESENTS", "박서연", "주식회사 누리바이오", "상호 비밀유지계약은 누리바이오의 대표이사 박서연과 … 서명하였다."),
                ("REPRESENTS", "이도윤", "한빛데이터 주식회사", "상호 비밀유지계약은 누리바이오의 대표이사 박서연과 … 서명하였다."),
                ("AMENDS", "공동연구 협약서", "상호 비밀유지계약", "공동연구 협약서는 상호 비밀유지계약을 보완하는 계약으로, … 협의 중이다."),
                ("REPRESENTS", "정하늘", "주식회사 누리바이오", "- 누리바이오: 정하늘 연구기획팀장"),
                ("REPRESENTS", "오세훈", "한빛데이터 주식회사", "- 한빛데이터: 오세훈 사업개발 매니저"),
            ],
        },
        {
            "n": 5, "ext": "txt",
            "text": """\
SUPPLY AGREEMENT No. SA-2026-118
Effective date: 2 February 2026

PARTIES (name, registered city)
Buyer ........ Ostrava Cycle Works s.r.o. (Brno)
Supplier ..... Tamsin Alloys Ltd (Sheffield)
Logistics .... Velde Freight BV (Rotterdam)

1. The Supply Agreement No. SA-2026-118 (the "Supply Agreement") is made between Ostrava Cycle Works s.r.o. as buyer and Tamsin Alloys Ltd as supplier. Velde Freight BV carries the goods under its own terms and is not a party to the Supply Agreement.

2. The buyer will purchase at least 12,000 aluminium frames per year in three sizes. The Supply Agreement includes Clause 4 Price Adjustment, which links the unit price to the published aluminium index every quarter, and Clause 6 Delivery and Risk, under which risk passes when the frames are unloaded at the buyer's dock.

3. Clause 14 Governing Law states that the Supply Agreement is governed by the laws of the Czech Republic. Disputes go to arbitration in the buyer's home city.

4. A Quality Side Letter dated 20 February 2026 supplements the Supply Agreement. It sets a defect limit of 0.5 percent per batch and a joint audit once a year.

5. Signatures
For Ostrava Cycle Works s.r.o.: Tereza Novotna, Purchasing Director
For Tamsin Alloys Ltd: Gareth Pryce, Managing Director
Both signed the Supply Agreement on 2 February 2026.
""",
            "entities": [
                ("Contract", "Supply Agreement No. SA-2026-118", ["Supply Agreement"]),
                ("Contract", "Quality Side Letter", []),
                ("Party", "Ostrava Cycle Works s.r.o.", []),
                ("Party", "Tamsin Alloys Ltd", []),
                ("Party", "Velde Freight BV", []),
                ("Place", "Brno", []),
                ("Place", "Sheffield", []),
                ("Place", "Rotterdam", []),
                ("Place", "Czech Republic", []),
                ("Clause", "Clause 4 Price Adjustment", []),
                ("Clause", "Clause 6 Delivery and Risk", []),
                ("Clause", "Clause 14 Governing Law", []),
                ("Person", "Tereza Novotna", []),
                ("Person", "Gareth Pryce", []),
            ],
            "relations": [
                ("LOCATED_IN", "Ostrava Cycle Works s.r.o.", "Brno", "PARTIES (name, registered city) … Ostrava Cycle Works s.r.o. (Brno)"),
                ("LOCATED_IN", "Tamsin Alloys Ltd", "Sheffield", "Supplier ..... Tamsin Alloys Ltd (Sheffield)"),
                ("LOCATED_IN", "Velde Freight BV", "Rotterdam", "Logistics .... Velde Freight BV (Rotterdam)"),
                ("PARTY_TO", "Ostrava Cycle Works s.r.o.", "Supply Agreement No. SA-2026-118", "The Supply Agreement No. SA-2026-118 (the \"Supply Agreement\") is made … as supplier."),
                ("PARTY_TO", "Tamsin Alloys Ltd", "Supply Agreement No. SA-2026-118", "The Supply Agreement No. SA-2026-118 (the \"Supply Agreement\") is made … as supplier."),
                ("HAS_CLAUSE", "Supply Agreement No. SA-2026-118", "Clause 4 Price Adjustment", "The Supply Agreement includes Clause 4 … unloaded at the buyer's dock."),
                ("HAS_CLAUSE", "Supply Agreement No. SA-2026-118", "Clause 6 Delivery and Risk", "The Supply Agreement includes Clause 4 … unloaded at the buyer's dock."),
                ("HAS_CLAUSE", "Supply Agreement No. SA-2026-118", "Clause 14 Governing Law", "Clause 14 Governing Law states that … laws of the Czech Republic."),
                ("GOVERNED_BY", "Supply Agreement No. SA-2026-118", "Czech Republic", "Clause 14 Governing Law states that … laws of the Czech Republic."),
                ("AMENDS", "Quality Side Letter", "Supply Agreement No. SA-2026-118", "A Quality Side Letter dated 20 February 2026 supplements the Supply Agreement."),
                ("REPRESENTS", "Tereza Novotna", "Ostrava Cycle Works s.r.o.", "For Ostrava Cycle Works s.r.o.: Tereza Novotna, Purchasing Director"),
                ("REPRESENTS", "Gareth Pryce", "Tamsin Alloys Ltd", "For Tamsin Alloys Ltd: Gareth Pryce, Managing Director"),
                ("SIGNED", "Tereza Novotna", "Supply Agreement No. SA-2026-118", "For Ostrava Cycle Works s.r.o.: Tereza Novotna … on 2 February 2026."),
                ("SIGNED", "Gareth Pryce", "Supply Agreement No. SA-2026-118", "For Tamsin Alloys Ltd: Gareth Pryce … on 2 February 2026."),
            ],
        },
        {
            "n": 6, "ext": "md",
            "text": """\
# Memo: renewal of the consulting contract with Arden Advisory Group

**To:** Nadia Okonkwo, VP Operations, Lumen Freight Inc.
**From:** Felix Hartmann, Associate, Rowe & Lindqvist LLP
**Date:** 9 November 2026

## Background

Lumen Freight Inc. and Arden Advisory Group entered into the Consulting Services Agreement on 1 December 2024. Lumen Freight Inc. is headquartered in Chicago and Arden Advisory Group is based in Denver. The Consulting Services Agreement is governed by the laws of Illinois and expires on 30 November 2026.

The Consulting Services Agreement contains Section 3 Deliverables and Section 8 Non-Solicitation. Section 8 Non-Solicitation bars Lumen from hiring Arden consultants for one year after the engagement ends.

## The renewal draft

Renewal Agreement 2027 renews the Consulting Services Agreement for twelve months at a fee of USD 22,500 per month. The draft came from Arden on 2 November and has not been signed by either side.

Victor Lindgren signed the Consulting Services Agreement for Arden Advisory Group in 2024 but has since left the firm. Nadia Okonkwo signed it for Lumen Freight Inc.

## Recommendation

We recommend that Lumen accept the renewal only after the non-solicitation period is cut to six months. We also suggest that the new deliverables list name the quarterly route audit explicitly, because the current wording has caused two invoice disputes this year.
""",
            "entities": [
                ("Contract", "Consulting Services Agreement", []),
                ("Contract", "Renewal Agreement 2027", []),
                ("Party", "Lumen Freight Inc.", ["Lumen"]),
                ("Party", "Arden Advisory Group", ["Arden"]),
                ("Party", "Rowe & Lindqvist LLP", []),
                ("Place", "Chicago", []),
                ("Place", "Denver", []),
                ("Place", "Illinois", []),
                ("Clause", "Section 3 Deliverables", []),
                ("Clause", "Section 8 Non-Solicitation", []),
                ("Person", "Nadia Okonkwo", []),
                ("Person", "Felix Hartmann", []),
                ("Person", "Victor Lindgren", []),
            ],
            "relations": [
                ("REPRESENTS", "Nadia Okonkwo", "Lumen Freight Inc.", "**To:** Nadia Okonkwo, VP Operations, Lumen Freight Inc."),
                ("REPRESENTS", "Felix Hartmann", "Rowe & Lindqvist LLP", "**From:** Felix Hartmann, Associate, Rowe & Lindqvist LLP"),
                ("PARTY_TO", "Lumen Freight Inc.", "Consulting Services Agreement", "Lumen Freight Inc. and Arden Advisory Group entered into the Consulting Services Agreement on 1 December 2024."),
                ("PARTY_TO", "Arden Advisory Group", "Consulting Services Agreement", "Lumen Freight Inc. and Arden Advisory Group entered into the Consulting Services Agreement on 1 December 2024."),
                ("LOCATED_IN", "Lumen Freight Inc.", "Chicago", "Lumen Freight Inc. is headquartered in Chicago and Arden Advisory Group is based in Denver."),
                ("LOCATED_IN", "Arden Advisory Group", "Denver", "Lumen Freight Inc. is headquartered in Chicago and Arden Advisory Group is based in Denver."),
                ("GOVERNED_BY", "Consulting Services Agreement", "Illinois", "The Consulting Services Agreement is governed by the laws of Illinois and expires on 30 November 2026."),
                ("HAS_CLAUSE", "Consulting Services Agreement", "Section 3 Deliverables", "The Consulting Services Agreement contains Section 3 Deliverables and Section 8 Non-Solicitation."),
                ("HAS_CLAUSE", "Consulting Services Agreement", "Section 8 Non-Solicitation", "The Consulting Services Agreement contains Section 3 Deliverables and Section 8 Non-Solicitation."),
                ("AMENDS", "Renewal Agreement 2027", "Consulting Services Agreement", "Renewal Agreement 2027 renews the Consulting Services Agreement for twelve months at a fee of USD 22,500 per month."),
                ("SIGNED", "Victor Lindgren", "Consulting Services Agreement", "Victor Lindgren signed the Consulting Services Agreement for Arden Advisory Group in 2024 but has since left the firm."),
                ("REPRESENTS", "Victor Lindgren", "Arden Advisory Group", "Victor Lindgren signed the Consulting Services Agreement for Arden Advisory Group in 2024 but has since left the firm."),
                ("SIGNED", "Nadia Okonkwo", "Consulting Services Agreement", "Victor Lindgren signed the Consulting Services Agreement … Nadia Okonkwo signed it for Lumen Freight Inc."),
            ],
        },
    ],
}


# ---------------------------------------------------------------------------------------
# orders
# ---------------------------------------------------------------------------------------

DOMAINS["orders"] = {
    "schema": {
        "entity_types": [
            etype("Customer", "A named business or person that buys goods",
                  segment=prop("string", ["retail", "wholesale", "enterprise", "public"])),
            etype("Supplier", "A named manufacturer or vendor that makes or supplies products",
                  lead_time_days=prop("integer")),
            etype("Product", "A named product, with its SKU code as an alias when the text gives one",
                  sku=prop("string"), unit_price=prop("number")),
            etype("Order", "A purchase order or sales order, named by its order number",
                  order_date=prop("date"), status=prop("string", ["open", "shipped", "delivered", "cancelled"])),
            etype("Invoice", "An invoice, named by its invoice number",
                  invoice_date=prop("date"), amount_due=prop("number")),
            etype("Warehouse", "A named warehouse, fulfillment center, distribution center or depot",
                  city=prop("string")),
        ],
        "relation_types": [
            rtype("PLACED", "Customer", "Order", "Customer placed or submitted Order"),
            rtype("CONTAINS", "Order", "Product", "Order includes Product as a line item"),
            rtype("SUPPLIED_BY", "Product", "Supplier", "Product is made or supplied by Supplier"),
            rtype("FULFILLED_FROM", "Order", "Warehouse", "Order is (or will be) shipped or fulfilled from Warehouse"),
            rtype("STOCKED_AT", "Product", "Warehouse", "Product is currently held in stock at Warehouse"),
            rtype("BILLS", "Invoice", "Order", "Invoice bills Order"),
            rtype("ISSUED_TO", "Invoice", "Customer", "Invoice is addressed to Customer"),
            rtype("REPLACES", "Product", "Product", "Product replaces or succeeds an older Product"),
        ],
    },
    "docs": [
        {
            "n": 1, "ext": "txt",
            "text": """\
Subject: PO-4471 confirmed - Fernhill Outdoor

Hi team,

Fernhill Outdoor placed PO-4471 on 6 October 2026. The order ships from the Reno Fulfillment Center once the last line is in stock, so please do not split it.

Line items for PO-4471:
SKU      Product                    Qty   Unit price
HL-200   Halcyon Desk Lamp          40    USD 34.00
TR-15    Trailhead Thermos 1L       120   USD 18.50
CB-09    Cobalt Bivy Bag            25    USD 96.00

The Halcyon Desk Lamp is made by Lumora Lighting Co., and the Trailhead Thermos 1L and the Cobalt Bivy Bag are both supplied by Northpeak Goods. The Cobalt Bivy Bag replaces the older Cobalt Bivy Classic.

Stock check: the Reno Fulfillment Center holds the Halcyon Desk Lamp and the Trailhead Thermos 1L. The Cobalt Bivy Bag is held at the Ogden Distribution Hub for now.

Fernhill Outdoor also asked about PO-4390, which it submitted last month. PO-4390 was fulfilled from the Ogden Distribution Hub and has been billed on invoice INV-77120.

Thanks,
Marta Ruiz
Order desk
""",
            "entities": [
                ("Customer", "Fernhill Outdoor", []),
                ("Order", "PO-4471", []),
                ("Order", "PO-4390", []),
                ("Product", "Halcyon Desk Lamp", ["HL-200"]),
                ("Product", "Trailhead Thermos 1L", ["TR-15"]),
                ("Product", "Cobalt Bivy Bag", ["CB-09"]),
                ("Product", "Cobalt Bivy Classic", []),
                ("Supplier", "Lumora Lighting Co.", []),
                ("Supplier", "Northpeak Goods", []),
                ("Warehouse", "Reno Fulfillment Center", []),
                ("Warehouse", "Ogden Distribution Hub", []),
                ("Invoice", "INV-77120", []),
            ],
            "relations": [
                ("PLACED", "Fernhill Outdoor", "PO-4471", "Fernhill Outdoor placed PO-4471 on 6 October 2026."),
                ("FULFILLED_FROM", "PO-4471", "Reno Fulfillment Center", "Fernhill Outdoor placed PO-4471 … so please do not split it."),
                ("CONTAINS", "PO-4471", "Halcyon Desk Lamp", "Line items for PO-4471: … USD 96.00"),
                ("CONTAINS", "PO-4471", "Trailhead Thermos 1L", "Line items for PO-4471: … USD 96.00"),
                ("CONTAINS", "PO-4471", "Cobalt Bivy Bag", "Line items for PO-4471: … USD 96.00"),
                ("SUPPLIED_BY", "Halcyon Desk Lamp", "Lumora Lighting Co.", "The Halcyon Desk Lamp is made by … supplied by Northpeak Goods."),
                ("SUPPLIED_BY", "Trailhead Thermos 1L", "Northpeak Goods", "The Halcyon Desk Lamp is made by … supplied by Northpeak Goods."),
                ("SUPPLIED_BY", "Cobalt Bivy Bag", "Northpeak Goods", "The Halcyon Desk Lamp is made by … supplied by Northpeak Goods."),
                ("REPLACES", "Cobalt Bivy Bag", "Cobalt Bivy Classic", "The Cobalt Bivy Bag replaces the older Cobalt Bivy Classic."),
                ("STOCKED_AT", "Halcyon Desk Lamp", "Reno Fulfillment Center", "Stock check: the Reno Fulfillment Center holds … Trailhead Thermos 1L."),
                ("STOCKED_AT", "Trailhead Thermos 1L", "Reno Fulfillment Center", "Stock check: the Reno Fulfillment Center holds … Trailhead Thermos 1L."),
                ("STOCKED_AT", "Cobalt Bivy Bag", "Ogden Distribution Hub", "The Cobalt Bivy Bag is held at the Ogden Distribution Hub for now."),
                ("PLACED", "Fernhill Outdoor", "PO-4390", "Fernhill Outdoor also asked about PO-4390, which it submitted last month."),
                ("FULFILLED_FROM", "PO-4390", "Ogden Distribution Hub", "PO-4390 was fulfilled from the Ogden Distribution Hub … invoice INV-77120."),
                ("BILLS", "INV-77120", "PO-4390", "PO-4390 was fulfilled from the Ogden Distribution Hub … invoice INV-77120."),
            ],
        },
        {
            "n": 2, "ext": "md",
            "text": """\
# Invoice INV-2026-0912

**Issued by:** Saltmarsh Ceramics Ltd, 14 Harbour Row, Whitby
**Bill to:** Copper Kettle Cafés Group
**Invoice date:** 2026-09-30
**Due:** 2026-10-30

This invoice bills purchase order PO-8812, which Copper Kettle Cafés Group placed on 2026-09-12. PO-8812 was shipped from the Whitby Kiln Warehouse on 2026-09-28 in two pallets.

## Lines of PO-8812

| Product | Supplier | Qty | Unit (GBP) | Line total |
|---|---|---|---|---|
| Tidepool Mug 350ml | Saltmarsh Ceramics Ltd | 600 | 6.20 | 3,720.00 |
| Tidepool Saucer | Saltmarsh Ceramics Ltd | 600 | 3.10 | 1,860.00 |
| Barista Pitcher 600ml | Ferro Steelworks | 80 | 14.75 | 1,180.00 |

Subtotal GBP 6,760.00, VAT GBP 1,352.00, total due GBP 8,112.00.

## Notes

The Tidepool Mug 350ml replaces the Tidepool Mug 300ml, which is no longer sold. Copper Kettle Cafés Group has also placed PO-8840, which contains 200 units of the Tidepool Saucer; PO-8840 will be invoiced separately. The Barista Pitcher 600ml is stocked at the Leeds Cross-Dock rather than at the Whitby Kiln Warehouse, so its delivery note is separate.

Please quote the invoice number on your remittance.
""",
            "entities": [
                ("Invoice", "INV-2026-0912", []),
                ("Supplier", "Saltmarsh Ceramics Ltd", []),
                ("Supplier", "Ferro Steelworks", []),
                ("Customer", "Copper Kettle Cafés Group", []),
                ("Order", "PO-8812", []),
                ("Order", "PO-8840", []),
                ("Warehouse", "Whitby Kiln Warehouse", []),
                ("Warehouse", "Leeds Cross-Dock", []),
                ("Product", "Tidepool Mug 350ml", []),
                ("Product", "Tidepool Saucer", []),
                ("Product", "Barista Pitcher 600ml", []),
                ("Product", "Tidepool Mug 300ml", []),
            ],
            "relations": [
                ("ISSUED_TO", "INV-2026-0912", "Copper Kettle Cafés Group", "# Invoice INV-2026-0912 … **Bill to:** Copper Kettle Cafés Group"),
                ("BILLS", "INV-2026-0912", "PO-8812", "# Invoice INV-2026-0912 … which Copper Kettle Cafés Group placed on 2026-09-12."),
                ("PLACED", "Copper Kettle Cafés Group", "PO-8812", "This invoice bills purchase order PO-8812, which Copper Kettle Cafés Group placed on 2026-09-12."),
                ("FULFILLED_FROM", "PO-8812", "Whitby Kiln Warehouse", "PO-8812 was shipped from the Whitby Kiln Warehouse on 2026-09-28 in two pallets."),
                ("CONTAINS", "PO-8812", "Tidepool Mug 350ml", "## Lines of PO-8812 … | 1,180.00 |"),
                ("CONTAINS", "PO-8812", "Tidepool Saucer", "## Lines of PO-8812 … | 1,180.00 |"),
                ("CONTAINS", "PO-8812", "Barista Pitcher 600ml", "## Lines of PO-8812 … | 1,180.00 |"),
                ("SUPPLIED_BY", "Tidepool Mug 350ml", "Saltmarsh Ceramics Ltd", "| Tidepool Mug 350ml | Saltmarsh Ceramics Ltd | 600 | 6.20 | 3,720.00 |"),
                ("SUPPLIED_BY", "Tidepool Saucer", "Saltmarsh Ceramics Ltd", "| Tidepool Saucer | Saltmarsh Ceramics Ltd | 600 | 3.10 | 1,860.00 |"),
                ("SUPPLIED_BY", "Barista Pitcher 600ml", "Ferro Steelworks", "| Barista Pitcher 600ml | Ferro Steelworks | 80 | 14.75 | 1,180.00 |"),
                ("REPLACES", "Tidepool Mug 350ml", "Tidepool Mug 300ml", "The Tidepool Mug 350ml replaces the Tidepool Mug 300ml, which is no longer sold."),
                ("PLACED", "Copper Kettle Cafés Group", "PO-8840", "Copper Kettle Cafés Group has also placed PO-8840, … will be invoiced separately."),
                ("CONTAINS", "PO-8840", "Tidepool Saucer", "Copper Kettle Cafés Group has also placed PO-8840, … will be invoiced separately."),
                ("STOCKED_AT", "Barista Pitcher 600ml", "Leeds Cross-Dock", "The Barista Pitcher 600ml is stocked at the Leeds Cross-Dock … delivery note is separate."),
            ],
        },
        {
            "n": 3, "ext": "txt",
            "text": """\
CATALOG UPDATE - AUTUMN 2026 (internal)

Four products join the catalog this season, and one is retired.

The Aurora Standing Desk is manufactured by Kvist Furniture AB. It replaces the Aurora Desk Mk1, whose lift motor failed too often under heavy loads. The Aurora Standing Desk is stocked at the Gdansk Distribution Center and at the Rotterdam Hub.

The Pebble Monitor Arm is supplied by Ardent Mounts Ltd and is held only at the Rotterdam Hub. The Lull Acoustic Panel is supplied by Feltwerk GmbH. It is stocked at the Gdansk Distribution Center, where it ships in packs of four.

Price list (EUR, excl. VAT)
Aurora Standing Desk ....... 489.00   supplier: Kvist Furniture AB
Pebble Monitor Arm ......... 79.00    supplier: Ardent Mounts Ltd
Lull Acoustic Panel ........ 54.00    supplier: Feltwerk GmbH
Drift Cable Tray ........... 19.00    supplier: Ardent Mounts Ltd

The Aurora Desk Mk1 is retired and can no longer be ordered.

Early demand
Brightline Coworking placed SO-30551 for 60 units of the Aurora Standing Desk. SO-30551 will be fulfilled from the Gdansk Distribution Center in two waves. Halden Schools placed SO-30560, which contains 400 units of the Lull Acoustic Panel and 30 units of the Pebble Monitor Arm.

Sales should quote six weeks of lead time for any order above 100 desks.
""",
            "entities": [
                ("Product", "Aurora Standing Desk", []),
                ("Product", "Aurora Desk Mk1", []),
                ("Product", "Pebble Monitor Arm", []),
                ("Product", "Lull Acoustic Panel", []),
                ("Product", "Drift Cable Tray", []),
                ("Supplier", "Kvist Furniture AB", []),
                ("Supplier", "Ardent Mounts Ltd", []),
                ("Supplier", "Feltwerk GmbH", []),
                ("Warehouse", "Gdansk Distribution Center", []),
                ("Warehouse", "Rotterdam Hub", []),
                ("Customer", "Brightline Coworking", []),
                ("Customer", "Halden Schools", []),
                ("Order", "SO-30551", []),
                ("Order", "SO-30560", []),
            ],
            "relations": [
                ("SUPPLIED_BY", "Aurora Standing Desk", "Kvist Furniture AB", "The Aurora Standing Desk is manufactured by Kvist Furniture AB."),
                ("REPLACES", "Aurora Standing Desk", "Aurora Desk Mk1", "The Aurora Standing Desk is manufactured by … under heavy loads."),
                ("STOCKED_AT", "Aurora Standing Desk", "Gdansk Distribution Center", "The Aurora Standing Desk is stocked at the Gdansk Distribution Center and at the Rotterdam Hub."),
                ("STOCKED_AT", "Aurora Standing Desk", "Rotterdam Hub", "The Aurora Standing Desk is stocked at the Gdansk Distribution Center and at the Rotterdam Hub."),
                ("SUPPLIED_BY", "Pebble Monitor Arm", "Ardent Mounts Ltd", "The Pebble Monitor Arm is supplied by Ardent Mounts Ltd and is held only at the Rotterdam Hub."),
                ("STOCKED_AT", "Pebble Monitor Arm", "Rotterdam Hub", "The Pebble Monitor Arm is supplied by Ardent Mounts Ltd and is held only at the Rotterdam Hub."),
                ("SUPPLIED_BY", "Lull Acoustic Panel", "Feltwerk GmbH", "The Lull Acoustic Panel is supplied by Feltwerk GmbH."),
                ("STOCKED_AT", "Lull Acoustic Panel", "Gdansk Distribution Center", "The Lull Acoustic Panel is supplied by Feltwerk GmbH. … ships in packs of four."),
                ("SUPPLIED_BY", "Drift Cable Tray", "Ardent Mounts Ltd", "Drift Cable Tray ........... 19.00    supplier: Ardent Mounts Ltd"),
                ("PLACED", "Brightline Coworking", "SO-30551", "Brightline Coworking placed SO-30551 for 60 units of the Aurora Standing Desk."),
                ("CONTAINS", "SO-30551", "Aurora Standing Desk", "Brightline Coworking placed SO-30551 for 60 units of the Aurora Standing Desk."),
                ("FULFILLED_FROM", "SO-30551", "Gdansk Distribution Center", "SO-30551 will be fulfilled from the Gdansk Distribution Center in two waves."),
                ("PLACED", "Halden Schools", "SO-30560", "Halden Schools placed SO-30560, which contains … Pebble Monitor Arm."),
                ("CONTAINS", "SO-30560", "Lull Acoustic Panel", "Halden Schools placed SO-30560, which contains … Pebble Monitor Arm."),
                ("CONTAINS", "SO-30560", "Pebble Monitor Arm", "Halden Schools placed SO-30560, which contains … Pebble Monitor Arm."),
            ],
        },
        {
            "n": 4, "ext": "txt",
            "text": """\
주문 처리 메모 (2026년 11월 3일)

주식회사 다온마켓은 11월 2일 발주서 PO-K2207을 제출했다. PO-K2207에는 한결 무선청소기 H5, 한결 물걸레 패드, 소담 전기포트가 포함되어 있다. PO-K2207은 이천 물류센터에서 출고된다.

한결 무선청소기 H5와 한결 물걸레 패드는 한결전자에서 공급받는다. 소담 전기포트는 소담리빙이 제조한다. 소담 전기포트는 연말 판촉 기간이라 단가가 8% 인하된 가격으로 반영되었다.

재고 현황
- 이천 물류센터: 한결 무선청소기 H5, 소담 전기포트
- 평택 물류센터: 한결 물걸레 패드

이천 물류센터에 한결 물걸레 패드 재고가 없어 출고 일정이 하루 늦어질 수 있다. 고객사에는 11월 4일 오전까지 확정 일정을 안내하기로 했다.

청구
세금계산서 INV-K-5530은 PO-K2207에 대해 발행되었으며, 수신처는 주식회사 다온마켓이다. 결제 조건은 월말 마감 후 30일이다.

참고
지난달 들어온 PO-K2150도 다온마켓이 제출한 발주이며, 이미 배송이 완료되었다. 반품 요청은 아직 없다.

배송 메모
고객사 요청에 따라 모든 상자에 발주 번호 라벨을 붙인다. 파손 위험이 있는 제품은 완충재를 두 겹으로 감싸고, 상자 윗면에 취급 주의 표시를 한다. 배송 기사에게는 오후 2시 이전 도착을 요청했으며, 하차는 고객사 창고 직원이 맡는다.

정산 메모
이번 달부터 할인 금액은 세금계산서에 별도 줄로 표시한다. 단가가 바뀐 품목은 발주 확인 단계에서 담당자가 금액을 직접 다시 계산해야 한다. 지난달에는 단가 반영이 늦어 정정 발행이 두 번 있었고, 고객사 회계 담당자의 항의를 받았다.

다음 할 일
출고 전날 오후에 재고 수량을 한 번 더 확인하고, 수량이 맞지 않으면 바로 영업 담당에게 알린다. 연말에는 주문이 평소보다 40% 정도 늘어날 것으로 보여, 12월 첫 주부터 포장 인력을 두 명 더 배치한다.
""",
            "entities": [
                ("Customer", "주식회사 다온마켓", ["다온마켓"]),
                ("Order", "PO-K2207", []),
                ("Order", "PO-K2150", []),
                ("Product", "한결 무선청소기 H5", []),
                ("Product", "한결 물걸레 패드", []),
                ("Product", "소담 전기포트", []),
                ("Supplier", "한결전자", []),
                ("Supplier", "소담리빙", []),
                ("Warehouse", "이천 물류센터", []),
                ("Warehouse", "평택 물류센터", []),
                ("Invoice", "INV-K-5530", []),
            ],
            "relations": [
                ("PLACED", "주식회사 다온마켓", "PO-K2207", "주식회사 다온마켓은 11월 2일 발주서 PO-K2207을 제출했다."),
                ("CONTAINS", "PO-K2207", "한결 무선청소기 H5", "PO-K2207에는 한결 무선청소기 H5, … 포함되어 있다."),
                ("CONTAINS", "PO-K2207", "한결 물걸레 패드", "PO-K2207에는 한결 무선청소기 H5, … 포함되어 있다."),
                ("CONTAINS", "PO-K2207", "소담 전기포트", "PO-K2207에는 한결 무선청소기 H5, … 포함되어 있다."),
                ("FULFILLED_FROM", "PO-K2207", "이천 물류센터", "PO-K2207은 이천 물류센터에서 출고된다."),
                ("SUPPLIED_BY", "한결 무선청소기 H5", "한결전자", "한결 무선청소기 H5와 한결 물걸레 패드는 한결전자에서 공급받는다."),
                ("SUPPLIED_BY", "한결 물걸레 패드", "한결전자", "한결 무선청소기 H5와 한결 물걸레 패드는 한결전자에서 공급받는다."),
                ("SUPPLIED_BY", "소담 전기포트", "소담리빙", "소담 전기포트는 소담리빙이 제조한다."),
                ("STOCKED_AT", "한결 무선청소기 H5", "이천 물류센터", "- 이천 물류센터: 한결 무선청소기 H5, 소담 전기포트"),
                ("STOCKED_AT", "소담 전기포트", "이천 물류센터", "- 이천 물류센터: 한결 무선청소기 H5, 소담 전기포트"),
                ("STOCKED_AT", "한결 물걸레 패드", "평택 물류센터", "- 평택 물류센터: 한결 물걸레 패드"),
                ("BILLS", "INV-K-5530", "PO-K2207", "세금계산서 INV-K-5530은 PO-K2207에 대해 발행되었으며, 수신처는 주식회사 다온마켓이다."),
                ("ISSUED_TO", "INV-K-5530", "주식회사 다온마켓", "세금계산서 INV-K-5530은 PO-K2207에 대해 발행되었으며, 수신처는 주식회사 다온마켓이다."),
                ("PLACED", "주식회사 다온마켓", "PO-K2150", "지난달 들어온 PO-K2150도 다온마켓이 제출한 발주이며, 이미 배송이 완료되었다."),
            ],
        },
        {
            "n": 5, "ext": "md",
            "text": """\
# Weekly order status - week 44

Prepared by the order desk for the Monday operations call.

| Order | Customer | Warehouse | Status |
|---|---|---|---|
| SO-1180 | Marigold Hotels | Columbus DC | shipped |
| SO-1184 | Juniper Clinics | Columbus DC | open |
| SO-1191 | Marigold Hotels | Memphis DC | delivered |

In the table, Customer is the account that placed the order and Warehouse is the site it ships from.

## Notes

SO-1180 contains the Vela Linen Set and the Vela Pillow Pair, both made by Oakmere Textiles. SO-1184 contains the Arc Scrub Top, which is supplied by Corran Medical Apparel.

The Arc Scrub Top is out of stock at the Columbus DC but is stocked at the Memphis DC. That is why SO-1184 is still open; moving it to the other site would add two days of transit, and Juniper Clinics asked us to wait instead.

Invoice INV-55021 was issued to Marigold Hotels for SO-1191. Payment is expected within 14 days.

## Next week

We expect SO-1184 to ship on Wednesday once the Columbus DC receives its next truck. No other orders are at risk.
""",
            "entities": [
                ("Order", "SO-1180", []),
                ("Order", "SO-1184", []),
                ("Order", "SO-1191", []),
                ("Customer", "Marigold Hotels", []),
                ("Customer", "Juniper Clinics", []),
                ("Warehouse", "Columbus DC", []),
                ("Warehouse", "Memphis DC", []),
                ("Product", "Vela Linen Set", []),
                ("Product", "Vela Pillow Pair", []),
                ("Product", "Arc Scrub Top", []),
                ("Supplier", "Oakmere Textiles", []),
                ("Supplier", "Corran Medical Apparel", []),
                ("Invoice", "INV-55021", []),
            ],
            "relations": [
                ("PLACED", "Marigold Hotels", "SO-1180", "| SO-1180 | Marigold Hotels | Columbus DC | shipped |"),
                ("PLACED", "Juniper Clinics", "SO-1184", "| SO-1184 | Juniper Clinics | Columbus DC | open |"),
                ("PLACED", "Marigold Hotels", "SO-1191", "| SO-1191 | Marigold Hotels | Memphis DC | delivered |"),
                ("FULFILLED_FROM", "SO-1180", "Columbus DC", "| SO-1180 | Marigold Hotels | Columbus DC | shipped |"),
                ("FULFILLED_FROM", "SO-1184", "Columbus DC", "| SO-1184 | Juniper Clinics | Columbus DC | open |"),
                ("FULFILLED_FROM", "SO-1191", "Memphis DC", "| SO-1191 | Marigold Hotels | Memphis DC | delivered |"),
                ("CONTAINS", "SO-1180", "Vela Linen Set", "SO-1180 contains the Vela Linen Set and the Vela Pillow Pair, both made by Oakmere Textiles."),
                ("CONTAINS", "SO-1180", "Vela Pillow Pair", "SO-1180 contains the Vela Linen Set and the Vela Pillow Pair, both made by Oakmere Textiles."),
                ("SUPPLIED_BY", "Vela Linen Set", "Oakmere Textiles", "SO-1180 contains the Vela Linen Set and the Vela Pillow Pair, both made by Oakmere Textiles."),
                ("SUPPLIED_BY", "Vela Pillow Pair", "Oakmere Textiles", "SO-1180 contains the Vela Linen Set and the Vela Pillow Pair, both made by Oakmere Textiles."),
                ("CONTAINS", "SO-1184", "Arc Scrub Top", "SO-1184 contains the Arc Scrub Top, which is supplied by Corran Medical Apparel."),
                ("SUPPLIED_BY", "Arc Scrub Top", "Corran Medical Apparel", "SO-1184 contains the Arc Scrub Top, which is supplied by Corran Medical Apparel."),
                ("STOCKED_AT", "Arc Scrub Top", "Memphis DC", "The Arc Scrub Top is out of stock at the Columbus DC but is stocked at the Memphis DC."),
                ("ISSUED_TO", "INV-55021", "Marigold Hotels", "Invoice INV-55021 was issued to Marigold Hotels for SO-1191."),
                ("BILLS", "INV-55021", "SO-1191", "Invoice INV-55021 was issued to Marigold Hotels for SO-1191."),
            ],
        },
        {
            "n": 6, "ext": "txt",
            "text": """\
INCIDENT NOTE: backorder on PO-6620

Summary. Greystone Builders Supply placed PO-6620 on 2 November 2026 for 500 units of the Tern Impact Driver and 200 units of the Tern Battery 4Ah. PO-6620 is being fulfilled from the Joliet Warehouse, which holds only 120 units of the Tern Impact Driver.

Root cause. The Tern Impact Driver is supplied by Tern Power Tools Ltd, whose September shipment arrived three weeks late. The Tern Battery 4Ah is supplied by Voltis Cells Co. and was not affected.

Interim fix. PO-6620 will also be fulfilled from the Gary Overflow Site, which stocks the Tern Impact Driver as a safety reserve. The first 120 drivers and all 200 batteries left the Joliet Warehouse on 5 November; the remaining 380 drivers follow on 12 November.

Billing. Invoice INV-31877 was issued to Greystone Builders Supply for the first partial shipment of PO-6620. A second invoice will follow the remaining drivers.

Related orders. Greystone Builders Supply also placed PO-6631, which contains the Tern Battery 4Ah and the Tern Drill Case. PO-6631 shipped complete from the Joliet Warehouse on 6 November.

Customer contact. Greystone has asked for a daily status update until the backorder is closed. Rosa Delgado on the account team owns that update.
""",
            "entities": [
                ("Customer", "Greystone Builders Supply", ["Greystone"]),
                ("Order", "PO-6620", []),
                ("Order", "PO-6631", []),
                ("Product", "Tern Impact Driver", []),
                ("Product", "Tern Battery 4Ah", []),
                ("Product", "Tern Drill Case", []),
                ("Supplier", "Tern Power Tools Ltd", []),
                ("Supplier", "Voltis Cells Co.", []),
                ("Warehouse", "Joliet Warehouse", []),
                ("Warehouse", "Gary Overflow Site", []),
                ("Invoice", "INV-31877", []),
            ],
            "relations": [
                ("PLACED", "Greystone Builders Supply", "PO-6620", "Summary. Greystone Builders Supply placed PO-6620 … Tern Battery 4Ah."),
                ("CONTAINS", "PO-6620", "Tern Impact Driver", "Summary. Greystone Builders Supply placed PO-6620 … Tern Battery 4Ah."),
                ("CONTAINS", "PO-6620", "Tern Battery 4Ah", "Summary. Greystone Builders Supply placed PO-6620 … Tern Battery 4Ah."),
                ("FULFILLED_FROM", "PO-6620", "Joliet Warehouse", "PO-6620 is being fulfilled from the Joliet Warehouse, which holds only 120 units of the Tern Impact Driver."),
                ("STOCKED_AT", "Tern Impact Driver", "Joliet Warehouse", "PO-6620 is being fulfilled from the Joliet Warehouse, which holds only 120 units of the Tern Impact Driver."),
                ("SUPPLIED_BY", "Tern Impact Driver", "Tern Power Tools Ltd", "The Tern Impact Driver is supplied by Tern Power Tools Ltd, whose September shipment arrived three weeks late."),
                ("SUPPLIED_BY", "Tern Battery 4Ah", "Voltis Cells Co.", "The Tern Battery 4Ah is supplied by Voltis Cells Co. and was not affected."),
                ("FULFILLED_FROM", "PO-6620", "Gary Overflow Site", "PO-6620 will also be fulfilled from the Gary Overflow Site, which stocks the Tern Impact Driver as a safety reserve."),
                ("STOCKED_AT", "Tern Impact Driver", "Gary Overflow Site", "PO-6620 will also be fulfilled from the Gary Overflow Site, which stocks the Tern Impact Driver as a safety reserve."),
                ("ISSUED_TO", "INV-31877", "Greystone Builders Supply", "Invoice INV-31877 was issued to Greystone Builders Supply for the first partial shipment of PO-6620."),
                ("BILLS", "INV-31877", "PO-6620", "Invoice INV-31877 was issued to Greystone Builders Supply for the first partial shipment of PO-6620."),
                ("PLACED", "Greystone Builders Supply", "PO-6631", "Greystone Builders Supply also placed PO-6631, which contains the Tern Battery 4Ah and the Tern Drill Case."),
                ("CONTAINS", "PO-6631", "Tern Battery 4Ah", "Greystone Builders Supply also placed PO-6631, which contains the Tern Battery 4Ah and the Tern Drill Case."),
                ("CONTAINS", "PO-6631", "Tern Drill Case", "Greystone Builders Supply also placed PO-6631, which contains the Tern Battery 4Ah and the Tern Drill Case."),
                ("FULFILLED_FROM", "PO-6631", "Joliet Warehouse", "PO-6631 shipped complete from the Joliet Warehouse on 6 November."),
            ],
        },
    ],
}


# ---------------------------------------------------------------------------------------
# papers
# ---------------------------------------------------------------------------------------

DOMAINS["papers"] = {
    "schema": {
        "entity_types": [
            etype("Paper", "A research paper, named by its full title as written",
                  year=prop("integer"), venue=prop("string")),
            etype("Author", "A named person who wrote or co-wrote a paper",
                  orcid=prop("string")),
            etype("Institution", "A named university, research lab, company or agency",
                  country=prop("string")),
            etype("Method", "A named model, algorithm, architecture or technique",
                  method_family=prop("string")),
            etype("Dataset", "A named dataset or benchmark",
                  num_examples=prop("integer"), modality=prop("string", ["text", "image", "audio", "tabular", "time_series", "multimodal"])),
        ],
        "relation_types": [
            rtype("AUTHORED", "Author", "Paper", "Author wrote or co-wrote Paper"),
            rtype("AFFILIATED_WITH", "Author", "Institution", "Author works at or is affiliated with Institution"),
            rtype("PROPOSES", "Paper", "Method", "Paper introduces Method as its own contribution"),
            rtype("EVALUATED_ON", "Paper", "Dataset", "Paper reports its own experiments on Dataset"),
            rtype("EXTENDS", "Method", "Method", "Method builds on, extends or modifies an earlier Method"),
            rtype("OUTPERFORMS", "Method", "Method", "Method is reported to beat another Method"),
            rtype("CITES", "Paper", "Paper", "Paper cites or discusses another Paper (a title named in a paper's own text counts)"),
            rtype("RELEASED_BY", "Dataset", "Institution", "Dataset was created, collected or released by Institution"),
        ],
    },
    "docs": [
        {
            "n": 1, "ext": "md",
            "text": """\
# TideNet: Lightweight Segmentation of Plankton Imagery

Authors: Mireille Okonjo (Halden Institute of Marine Science), Keiko Amari (Northgate University)

## Abstract

We present TideNet, a lightweight segmentation network for in-situ plankton images. TideNet builds on U-Lattice and replaces its encoder with depthwise separable blocks, which cuts memory use enough to run on a buoy-mounted camera. We report experiments on PlanktonSet-2 and CoralScan. On PlanktonSet-2, TideNet outperforms AtrousFormer by 3.1 mIoU while using one fifth of the parameters. It also beats U-Lattice on CoralScan by 2.4 mIoU.

## Related work

Encoder-decoder networks remain the default for marine imagery because labelled data is scarce and objects are small. U-Lattice was introduced in "U-Lattice: Dense Skip Paths for Image Segmentation" and is still the most common baseline in the field. PlanktonSet-2 was released by the Halden Institute of Marine Science in 2024; CoralScan was collected by Reefwatch Labs from reef surveys in shallow water. Both datasets contain hand-drawn masks for every organism larger than 20 pixels.

## Data availability

Code and trained weights are released under the Apache-2.0 license. Correspondence: Mireille Okonjo.
""",
            "entities": [
                ("Paper", "TideNet: Lightweight Segmentation of Plankton Imagery", []),
                ("Paper", "U-Lattice: Dense Skip Paths for Image Segmentation", []),
                ("Author", "Mireille Okonjo", []),
                ("Author", "Keiko Amari", []),
                ("Institution", "Halden Institute of Marine Science", []),
                ("Institution", "Northgate University", []),
                ("Institution", "Reefwatch Labs", []),
                ("Method", "TideNet", []),
                ("Method", "U-Lattice", []),
                ("Method", "AtrousFormer", []),
                ("Dataset", "PlanktonSet-2", []),
                ("Dataset", "CoralScan", []),
            ],
            "relations": [
                ("AUTHORED", "Mireille Okonjo", "TideNet: Lightweight Segmentation of Plankton Imagery", "# TideNet: Lightweight Segmentation of Plankton Imagery … Keiko Amari (Northgate University)"),
                ("AUTHORED", "Keiko Amari", "TideNet: Lightweight Segmentation of Plankton Imagery", "# TideNet: Lightweight Segmentation of Plankton Imagery … Keiko Amari (Northgate University)"),
                ("AFFILIATED_WITH", "Mireille Okonjo", "Halden Institute of Marine Science", "Authors: Mireille Okonjo (Halden Institute of Marine Science), Keiko Amari (Northgate University)"),
                ("AFFILIATED_WITH", "Keiko Amari", "Northgate University", "Authors: Mireille Okonjo (Halden Institute of Marine Science), Keiko Amari (Northgate University)"),
                ("PROPOSES", "TideNet: Lightweight Segmentation of Plankton Imagery", "TideNet", "We present TideNet, a lightweight segmentation network for in-situ plankton images.", SELF),
                ("EXTENDS", "TideNet", "U-Lattice", "TideNet builds on U-Lattice and replaces its encoder … buoy-mounted camera."),
                ("EVALUATED_ON", "TideNet: Lightweight Segmentation of Plankton Imagery", "PlanktonSet-2", "We report experiments on PlanktonSet-2 and CoralScan.", SELF),
                ("EVALUATED_ON", "TideNet: Lightweight Segmentation of Plankton Imagery", "CoralScan", "We report experiments on PlanktonSet-2 and CoralScan.", SELF),
                ("OUTPERFORMS", "TideNet", "AtrousFormer", "On PlanktonSet-2, TideNet outperforms AtrousFormer by 3.1 mIoU while using one fifth of the parameters."),
                ("OUTPERFORMS", "TideNet", "U-Lattice", "On PlanktonSet-2, TideNet outperforms … on CoralScan by 2.4 mIoU."),
                ("PROPOSES", "U-Lattice: Dense Skip Paths for Image Segmentation", "U-Lattice", "U-Lattice was introduced in \"U-Lattice: Dense Skip Paths for Image Segmentation\" and is still the most common baseline in the field."),
                ("CITES", "TideNet: Lightweight Segmentation of Plankton Imagery", "U-Lattice: Dense Skip Paths for Image Segmentation", "U-Lattice was introduced in \"U-Lattice: Dense Skip Paths for Image Segmentation\" and is still the most common baseline in the field.", SELF),
                ("RELEASED_BY", "PlanktonSet-2", "Halden Institute of Marine Science", "PlanktonSet-2 was released by … reef surveys in shallow water."),
                ("RELEASED_BY", "CoralScan", "Reefwatch Labs", "PlanktonSet-2 was released by … reef surveys in shallow water."),
            ],
        },
        {
            "n": 2, "ext": "txt",
            "text": """\
Sparse Retrieval Adapters for Low-Resource Question Answering
Lina Haddad (Carrow University) and Daniel Ferreira (Meridian AI Research)

1 Introduction

Open-domain question answering in low-resource languages still depends on retrievers trained for English. Such retrievers miss rare word forms and spend most of their capacity on languages they will never serve.

In this paper we propose Sparse Retrieval Adapters (SpRA), small adapter layers that sit on top of a frozen dense retriever. SpRA extends DenseBridge, the retriever introduced in "DenseBridge: Joint Passage Retrieval and Reading", by adding a learned sparse vocabulary for each target language. Only the adapters are trained, so a new language costs about 40 MB of extra weights.

We evaluate on two benchmarks. SwahiliQA-1k was released by Carrow University in 2025, and TyQA-Lite was released by Meridian AI Research. SpRA outperforms DenseBridge on both benchmarks, and it outperforms the lexical baseline TermMatch by 9 points of recall@20 on SwahiliQA-1k.

Contributions:
- the SpRA adapter and its training recipe (Section 3);
- a vocabulary-sharing scheme across related languages (Section 4);
- an error analysis of the questions that every system still gets wrong (Section 6).
""",
            "entities": [
                ("Paper", "Sparse Retrieval Adapters for Low-Resource Question Answering", []),
                ("Paper", "DenseBridge: Joint Passage Retrieval and Reading", []),
                ("Author", "Lina Haddad", []),
                ("Author", "Daniel Ferreira", []),
                ("Institution", "Carrow University", []),
                ("Institution", "Meridian AI Research", []),
                ("Method", "Sparse Retrieval Adapters", ["SpRA"]),
                ("Method", "DenseBridge", []),
                ("Method", "TermMatch", []),
                ("Dataset", "SwahiliQA-1k", []),
                ("Dataset", "TyQA-Lite", []),
            ],
            "relations": [
                ("AUTHORED", "Lina Haddad", "Sparse Retrieval Adapters for Low-Resource Question Answering", "Sparse Retrieval Adapters for Low-Resource Question Answering … (Meridian AI Research)"),
                ("AUTHORED", "Daniel Ferreira", "Sparse Retrieval Adapters for Low-Resource Question Answering", "Sparse Retrieval Adapters for Low-Resource Question Answering … (Meridian AI Research)"),
                ("AFFILIATED_WITH", "Lina Haddad", "Carrow University", "Lina Haddad (Carrow University) and Daniel Ferreira (Meridian AI Research)"),
                ("AFFILIATED_WITH", "Daniel Ferreira", "Meridian AI Research", "Lina Haddad (Carrow University) and Daniel Ferreira (Meridian AI Research)"),
                ("PROPOSES", "Sparse Retrieval Adapters for Low-Resource Question Answering", "Sparse Retrieval Adapters", "In this paper we propose Sparse Retrieval Adapters (SpRA), small adapter layers that sit on top of a frozen dense retriever.", SELF),
                ("EXTENDS", "Sparse Retrieval Adapters", "DenseBridge", "SpRA extends DenseBridge, the retriever introduced in … for each target language."),
                ("PROPOSES", "DenseBridge: Joint Passage Retrieval and Reading", "DenseBridge", "SpRA extends DenseBridge, the retriever introduced in … for each target language."),
                ("CITES", "Sparse Retrieval Adapters for Low-Resource Question Answering", "DenseBridge: Joint Passage Retrieval and Reading", "SpRA extends DenseBridge, the retriever introduced in … for each target language.", SELF),
                ("EVALUATED_ON", "Sparse Retrieval Adapters for Low-Resource Question Answering", "SwahiliQA-1k", "We evaluate on two benchmarks. … released by Meridian AI Research.", SELF),
                ("EVALUATED_ON", "Sparse Retrieval Adapters for Low-Resource Question Answering", "TyQA-Lite", "We evaluate on two benchmarks. … released by Meridian AI Research.", SELF),
                ("RELEASED_BY", "SwahiliQA-1k", "Carrow University", "SwahiliQA-1k was released by Carrow University in 2025, and TyQA-Lite was released by Meridian AI Research."),
                ("RELEASED_BY", "TyQA-Lite", "Meridian AI Research", "SwahiliQA-1k was released by Carrow University in 2025, and TyQA-Lite was released by Meridian AI Research."),
                ("OUTPERFORMS", "Sparse Retrieval Adapters", "DenseBridge", "SpRA outperforms DenseBridge on both benchmarks, … recall@20 on SwahiliQA-1k."),
                ("OUTPERFORMS", "Sparse Retrieval Adapters", "TermMatch", "SpRA outperforms DenseBridge on both benchmarks, … recall@20 on SwahiliQA-1k."),
            ],
        },
        {
            "n": 3, "ext": "txt",
            "text": """\
Graph Priors for Traffic Forecasting: A Replication Study

Henrik Vass, Amara Diallo - Oresund Technical University

2 Related Work

Graph-based forecasters dominate recent work on road traffic. RoadGCN was proposed in "RoadGCN: Graph Convolution over Road Networks", and FlowAttn was proposed in "Attention Is Enough for Traffic". STMixer extends RoadGCN with a temporal mixing block that shares weights across sensors. In the original reports, STMixer outperforms RoadGCN, and FlowAttn outperforms both of them on horizons shorter than 30 minutes.

The standard benchmark is MetroFlow-8, released by Kestrel Mobility Lab in 2023. It holds two years of loop-detector readings from 8 cities at five-minute resolution. Most published numbers on MetroFlow-8 use a random split, which leaks future traffic into training.

3 This Study

We re-run all three models on MetroFlow-8 with a strict chronological split and identical tuning budgets. Our paper also proposes GraphPrior-Lite, a regularizer that pulls the learned adjacency toward the physical road graph. GraphPrior-Lite can be added to any of the three models without changing their architecture. We report how much of each published gap survives the stricter protocol, and we release every configuration file.
""",
            "entities": [
                ("Paper", "Graph Priors for Traffic Forecasting: A Replication Study", []),
                ("Paper", "RoadGCN: Graph Convolution over Road Networks", []),
                ("Paper", "Attention Is Enough for Traffic", []),
                ("Author", "Henrik Vass", []),
                ("Author", "Amara Diallo", []),
                ("Institution", "Oresund Technical University", []),
                ("Institution", "Kestrel Mobility Lab", []),
                ("Method", "RoadGCN", []),
                ("Method", "FlowAttn", []),
                ("Method", "STMixer", []),
                ("Method", "GraphPrior-Lite", []),
                ("Dataset", "MetroFlow-8", []),
            ],
            "relations": [
                ("AUTHORED", "Henrik Vass", "Graph Priors for Traffic Forecasting: A Replication Study", "Graph Priors for Traffic Forecasting: A Replication Study … Oresund Technical University"),
                ("AUTHORED", "Amara Diallo", "Graph Priors for Traffic Forecasting: A Replication Study", "Graph Priors for Traffic Forecasting: A Replication Study … Oresund Technical University"),
                ("AFFILIATED_WITH", "Henrik Vass", "Oresund Technical University", "Henrik Vass, Amara Diallo - Oresund Technical University"),
                ("AFFILIATED_WITH", "Amara Diallo", "Oresund Technical University", "Henrik Vass, Amara Diallo - Oresund Technical University"),
                ("PROPOSES", "RoadGCN: Graph Convolution over Road Networks", "RoadGCN", "RoadGCN was proposed in … \"Attention Is Enough for Traffic\"."),
                ("PROPOSES", "Attention Is Enough for Traffic", "FlowAttn", "RoadGCN was proposed in … \"Attention Is Enough for Traffic\"."),
                ("CITES", "Graph Priors for Traffic Forecasting: A Replication Study", "RoadGCN: Graph Convolution over Road Networks", "RoadGCN was proposed in … \"Attention Is Enough for Traffic\".", SELF),
                ("CITES", "Graph Priors for Traffic Forecasting: A Replication Study", "Attention Is Enough for Traffic", "RoadGCN was proposed in … \"Attention Is Enough for Traffic\".", SELF),
                ("EXTENDS", "STMixer", "RoadGCN", "STMixer extends RoadGCN with a temporal mixing block that shares weights across sensors."),
                ("OUTPERFORMS", "STMixer", "RoadGCN", "In the original reports, STMixer outperforms RoadGCN, … shorter than 30 minutes."),
                ("OUTPERFORMS", "FlowAttn", "STMixer", "In the original reports, STMixer outperforms RoadGCN, … shorter than 30 minutes."),
                ("OUTPERFORMS", "FlowAttn", "RoadGCN", "In the original reports, STMixer outperforms RoadGCN, … shorter than 30 minutes."),
                ("RELEASED_BY", "MetroFlow-8", "Kestrel Mobility Lab", "The standard benchmark is MetroFlow-8, released by Kestrel Mobility Lab in 2023."),
                ("EVALUATED_ON", "Graph Priors for Traffic Forecasting: A Replication Study", "MetroFlow-8", "We re-run all three models on MetroFlow-8 with a strict chronological split and identical tuning budgets.", SELF),
                ("PROPOSES", "Graph Priors for Traffic Forecasting: A Replication Study", "GraphPrior-Lite", "Our paper also proposes GraphPrior-Lite, a regularizer that pulls the learned adjacency toward the physical road graph.", SELF),
            ],
        },
        {
            "n": 4, "ext": "md",
            "text": """\
# 저자원 한국어 음성 인식을 위한 음절 단위 증류

저자: 김하린(한빛과학기술원), 박소율(누리음성연구소)

## 초록

본 논문은 저자원 한국어 음성 인식을 위한 음절증류법을 제안한다. 음절증류법은 대형 교사 모델의 출력을 음절 단위로 압축하여 작은 학생 모델에 전달한다. 학생 모델의 크기는 교사 모델의 8% 수준이지만, 방언이 섞인 발화에서도 안정적으로 동작한다.

실험은 누리말뭉치-음성과 사투리셋에서 수행하였다. 누리말뭉치-음성은 누리음성연구소가 공개한 데이터셋이며, 사투리셋은 제주어보존센터가 구축하였다. 두 데이터셋 모두 전사 기준을 통일한 뒤 사용하였다.

음절증류법은 기존의 토큰증류법보다 성능이 높았으며, 문자 오류율이 1.8%p 낮았다.

## 서론

한국어 음성 인식은 표준어 낭독체에서는 이미 높은 정확도를 보이지만, 데이터가 적은 방언이나 고령 화자의 발화에서는 오류율이 크게 높아진다. 대형 모델을 그대로 배포하기에는 연산 비용이 커서, 작은 모델로 지식을 옮기는 증류 기법이 주목받고 있다. 그러나 기존 기법은 대부분 영어의 하위 단어 단위를 전제로 설계되어, 음절 구조가 뚜렷한 한국어의 특성을 충분히 살리지 못한다.

## 관련 연구

토큰증류법은 「음성 인식 모델의 토큰 수준 지식 증류」에서 처음 제안되었다. 음절증류법은 토큰증류법을 확장한 방법으로, 토큰 대신 음절을 증류 단위로 삼는다. 바람-L은 「바람: 대규모 한국어 음성 기반 모델」에서 소개된 대형 음성 모델이다.

## 한계

본 연구는 낭독체 발화가 대부분인 데이터로 실험하였으므로, 자유 발화에서의 성능은 추가 검증이 필요하다. 또한 학생 모델을 더 작게 만들었을 때 성능이 어떻게 변하는지는 후속 연구에서 다룬다. 학습에 쓴 코드와 설정 파일은 논문 게재 후 공개할 예정이며, 재현에 필요한 하이퍼파라미터는 부록에 모두 적었다.
""",
            "entities": [
                ("Paper", "저자원 한국어 음성 인식을 위한 음절 단위 증류", []),
                ("Paper", "음성 인식 모델의 토큰 수준 지식 증류", []),
                ("Paper", "바람: 대규모 한국어 음성 기반 모델", []),
                ("Author", "김하린", []),
                ("Author", "박소율", []),
                ("Institution", "한빛과학기술원", []),
                ("Institution", "누리음성연구소", []),
                ("Institution", "제주어보존센터", []),
                ("Method", "음절증류법", []),
                ("Method", "토큰증류법", []),
                ("Method", "바람-L", []),
                ("Dataset", "누리말뭉치-음성", []),
                ("Dataset", "사투리셋", []),
            ],
            "relations": [
                ("AUTHORED", "김하린", "저자원 한국어 음성 인식을 위한 음절 단위 증류", "# 저자원 한국어 음성 인식을 위한 음절 단위 증류 … 박소율(누리음성연구소)"),
                ("AUTHORED", "박소율", "저자원 한국어 음성 인식을 위한 음절 단위 증류", "# 저자원 한국어 음성 인식을 위한 음절 단위 증류 … 박소율(누리음성연구소)"),
                ("AFFILIATED_WITH", "김하린", "한빛과학기술원", "저자: 김하린(한빛과학기술원), 박소율(누리음성연구소)"),
                ("AFFILIATED_WITH", "박소율", "누리음성연구소", "저자: 김하린(한빛과학기술원), 박소율(누리음성연구소)"),
                ("PROPOSES", "저자원 한국어 음성 인식을 위한 음절 단위 증류", "음절증류법", "본 논문은 저자원 한국어 음성 인식을 위한 음절증류법을 제안한다.", SELF),
                ("EVALUATED_ON", "저자원 한국어 음성 인식을 위한 음절 단위 증류", "누리말뭉치-음성", "실험은 누리말뭉치-음성과 사투리셋에서 수행하였다.", SELF),
                ("EVALUATED_ON", "저자원 한국어 음성 인식을 위한 음절 단위 증류", "사투리셋", "실험은 누리말뭉치-음성과 사투리셋에서 수행하였다.", SELF),
                ("RELEASED_BY", "누리말뭉치-음성", "누리음성연구소", "누리말뭉치-음성은 누리음성연구소가 공개한 데이터셋이며, 사투리셋은 제주어보존센터가 구축하였다."),
                ("RELEASED_BY", "사투리셋", "제주어보존센터", "누리말뭉치-음성은 누리음성연구소가 공개한 데이터셋이며, 사투리셋은 제주어보존센터가 구축하였다."),
                ("OUTPERFORMS", "음절증류법", "토큰증류법", "음절증류법은 기존의 토큰증류법보다 성능이 높았으며, 문자 오류율이 1.8%p 낮았다."),
                ("PROPOSES", "음성 인식 모델의 토큰 수준 지식 증류", "토큰증류법", "토큰증류법은 「음성 인식 모델의 토큰 수준 지식 증류」에서 처음 제안되었다."),
                ("CITES", "저자원 한국어 음성 인식을 위한 음절 단위 증류", "음성 인식 모델의 토큰 수준 지식 증류", "토큰증류법은 「음성 인식 모델의 토큰 수준 지식 증류」에서 처음 제안되었다.", SELF),
                ("EXTENDS", "음절증류법", "토큰증류법", "음절증류법은 토큰증류법을 확장한 방법으로, 토큰 대신 음절을 증류 단위로 삼는다."),
                ("PROPOSES", "바람: 대규모 한국어 음성 기반 모델", "바람-L", "바람-L은 「바람: 대규모 한국어 음성 기반 모델」에서 소개된 대형 음성 모델이다."),
                ("CITES", "저자원 한국어 음성 인식을 위한 음절 단위 증류", "바람: 대규모 한국어 음성 기반 모델", "바람-L은 「바람: 대규모 한국어 음성 기반 모델」에서 소개된 대형 음성 모델이다.", SELF),
            ],
        },
        {
            "n": 5, "ext": "md",
            "text": """\
# Calibrated Uncertainty for Crop Yield Forecasts from Satellite Time Series

## Authors

| Author | Affiliation |
|---|---|
| Elena Marchetti | Verdana Agricultural University |
| Tomas Ibarra | Verdana Agricultural University |
| Grace Whitfield | Orbis Earth Analytics |

## Abstract

Yield forecasts guide insurance pricing and food-security planning, yet most models report a single number without a usable error band. We introduce YieldQuant, a quantile regression head for multispectral time series. YieldQuant builds on the TempoSat encoder, which was proposed in "TempoSat: Self-Supervised Encoders for Satellite Time Series", and keeps its weights frozen.

We evaluate on AgriSat-US and CropWatch-EU. AgriSat-US was released by Orbis Earth Analytics; CropWatch-EU was compiled by the European Crop Monitoring Office.

## Results (CRPS, lower is better)

| Method | AgriSat-US | CropWatch-EU |
|---|---|---|
| TempoSat + linear head | 0.142 | 0.188 |
| YieldQuant | 0.117 | 0.161 |

YieldQuant outperforms TempoSat on both datasets, and its 90% intervals cover 89.4% of the held-out county yields.
""",
            "entities": [
                ("Paper", "Calibrated Uncertainty for Crop Yield Forecasts from Satellite Time Series", []),
                ("Paper", "TempoSat: Self-Supervised Encoders for Satellite Time Series", []),
                ("Author", "Elena Marchetti", []),
                ("Author", "Tomas Ibarra", []),
                ("Author", "Grace Whitfield", []),
                ("Institution", "Verdana Agricultural University", []),
                ("Institution", "Orbis Earth Analytics", []),
                ("Institution", "European Crop Monitoring Office", []),
                ("Method", "YieldQuant", []),
                ("Method", "TempoSat", []),
                ("Dataset", "AgriSat-US", []),
                ("Dataset", "CropWatch-EU", []),
            ],
            "relations": [
                ("AUTHORED", "Elena Marchetti", "Calibrated Uncertainty for Crop Yield Forecasts from Satellite Time Series", "# Calibrated Uncertainty for Crop Yield Forecasts from Satellite Time Series … | Grace Whitfield | Orbis Earth Analytics |"),
                ("AUTHORED", "Tomas Ibarra", "Calibrated Uncertainty for Crop Yield Forecasts from Satellite Time Series", "# Calibrated Uncertainty for Crop Yield Forecasts from Satellite Time Series … | Grace Whitfield | Orbis Earth Analytics |"),
                ("AUTHORED", "Grace Whitfield", "Calibrated Uncertainty for Crop Yield Forecasts from Satellite Time Series", "# Calibrated Uncertainty for Crop Yield Forecasts from Satellite Time Series … | Grace Whitfield | Orbis Earth Analytics |"),
                ("AFFILIATED_WITH", "Elena Marchetti", "Verdana Agricultural University", "| Elena Marchetti | Verdana Agricultural University |"),
                ("AFFILIATED_WITH", "Tomas Ibarra", "Verdana Agricultural University", "| Tomas Ibarra | Verdana Agricultural University |"),
                ("AFFILIATED_WITH", "Grace Whitfield", "Orbis Earth Analytics", "| Grace Whitfield | Orbis Earth Analytics |"),
                ("PROPOSES", "Calibrated Uncertainty for Crop Yield Forecasts from Satellite Time Series", "YieldQuant", "We introduce YieldQuant, a quantile regression head for multispectral time series.", SELF),
                ("EXTENDS", "YieldQuant", "TempoSat", "YieldQuant builds on the TempoSat encoder, … keeps its weights frozen."),
                ("PROPOSES", "TempoSat: Self-Supervised Encoders for Satellite Time Series", "TempoSat", "YieldQuant builds on the TempoSat encoder, … keeps its weights frozen."),
                ("CITES", "Calibrated Uncertainty for Crop Yield Forecasts from Satellite Time Series", "TempoSat: Self-Supervised Encoders for Satellite Time Series", "YieldQuant builds on the TempoSat encoder, … keeps its weights frozen.", SELF),
                ("EVALUATED_ON", "Calibrated Uncertainty for Crop Yield Forecasts from Satellite Time Series", "AgriSat-US", "We evaluate on AgriSat-US and CropWatch-EU.", SELF),
                ("EVALUATED_ON", "Calibrated Uncertainty for Crop Yield Forecasts from Satellite Time Series", "CropWatch-EU", "We evaluate on AgriSat-US and CropWatch-EU.", SELF),
                ("RELEASED_BY", "AgriSat-US", "Orbis Earth Analytics", "AgriSat-US was released by Orbis Earth Analytics; CropWatch-EU was compiled by the European Crop Monitoring Office."),
                ("RELEASED_BY", "CropWatch-EU", "European Crop Monitoring Office", "AgriSat-US was released by Orbis Earth Analytics; CropWatch-EU was compiled by the European Crop Monitoring Office."),
                ("OUTPERFORMS", "YieldQuant", "TempoSat", "YieldQuant outperforms TempoSat on both datasets, … held-out county yields."),
            ],
        },
        {
            "n": 6, "ext": "txt",
            "text": """\
Federated Fine-Tuning Without Shared Vocabularies
Ruth Adeyemi, Lakemont University
Jonas Weller, Fennic Labs

Abstract. Federated fine-tuning usually assumes that all clients share one tokenizer, which breaks down when hospitals or banks in different countries train together. This paper introduces VocabFree-FL, which lets each client keep its own vocabulary and aligns the vocabularies through a shared byte-level bridge. VocabFree-FL extends FedSplit, a split-learning protocol. FedSplit was introduced in "FedSplit: Splitting Models Across Clients", written by Ruth Adeyemi and Omar Saleh.

Experiments. We test VocabFree-FL on MedNotes-Fed and on PolyChat-12. MedNotes-Fed was released by Fennic Labs; PolyChat-12 was assembled by Lakemont University from public chat logs in twelve languages. VocabFree-FL outperforms FedAvg-Tok on PolyChat-12 by 4.2 BLEU, and it matches FedSplit on MedNotes-Fed while sending 30% less data per round.

Discussion. Adeyemi's earlier analysis showed that vocabulary drift hurts rare languages most; the new results confirm the effect for 9 of the 12 languages. Weller contributed the privacy audit in Section 5, which bounds what a curious server can learn from the bridge.
""",
            "entities": [
                ("Paper", "Federated Fine-Tuning Without Shared Vocabularies", []),
                ("Paper", "FedSplit: Splitting Models Across Clients", []),
                ("Author", "Ruth Adeyemi", ["Adeyemi"]),
                ("Author", "Jonas Weller", ["Weller"]),
                ("Author", "Omar Saleh", []),
                ("Institution", "Lakemont University", []),
                ("Institution", "Fennic Labs", []),
                ("Method", "VocabFree-FL", []),
                ("Method", "FedSplit", []),
                ("Method", "FedAvg-Tok", []),
                ("Dataset", "MedNotes-Fed", []),
                ("Dataset", "PolyChat-12", []),
            ],
            "relations": [
                ("AUTHORED", "Ruth Adeyemi", "Federated Fine-Tuning Without Shared Vocabularies", "Federated Fine-Tuning Without Shared Vocabularies … Jonas Weller, Fennic Labs"),
                ("AUTHORED", "Jonas Weller", "Federated Fine-Tuning Without Shared Vocabularies", "Federated Fine-Tuning Without Shared Vocabularies … Jonas Weller, Fennic Labs"),
                ("AFFILIATED_WITH", "Ruth Adeyemi", "Lakemont University", "Ruth Adeyemi, Lakemont University"),
                ("AFFILIATED_WITH", "Jonas Weller", "Fennic Labs", "Jonas Weller, Fennic Labs"),
                ("PROPOSES", "Federated Fine-Tuning Without Shared Vocabularies", "VocabFree-FL", "This paper introduces VocabFree-FL, … a shared byte-level bridge.", SELF),
                ("EXTENDS", "VocabFree-FL", "FedSplit", "VocabFree-FL extends FedSplit, a split-learning protocol."),
                ("PROPOSES", "FedSplit: Splitting Models Across Clients", "FedSplit", "FedSplit was introduced in \"FedSplit: Splitting Models Across Clients\", written by Ruth Adeyemi and Omar Saleh."),
                ("AUTHORED", "Ruth Adeyemi", "FedSplit: Splitting Models Across Clients", "FedSplit was introduced in \"FedSplit: Splitting Models Across Clients\", written by Ruth Adeyemi and Omar Saleh."),
                ("AUTHORED", "Omar Saleh", "FedSplit: Splitting Models Across Clients", "FedSplit was introduced in \"FedSplit: Splitting Models Across Clients\", written by Ruth Adeyemi and Omar Saleh."),
                ("CITES", "Federated Fine-Tuning Without Shared Vocabularies", "FedSplit: Splitting Models Across Clients", "FedSplit was introduced in \"FedSplit: Splitting Models Across Clients\", written by Ruth Adeyemi and Omar Saleh.", SELF),
                ("EVALUATED_ON", "Federated Fine-Tuning Without Shared Vocabularies", "MedNotes-Fed", "We test VocabFree-FL on MedNotes-Fed and on PolyChat-12.", SELF),
                ("EVALUATED_ON", "Federated Fine-Tuning Without Shared Vocabularies", "PolyChat-12", "We test VocabFree-FL on MedNotes-Fed and on PolyChat-12.", SELF),
                ("RELEASED_BY", "MedNotes-Fed", "Fennic Labs", "MedNotes-Fed was released by Fennic Labs; … in twelve languages."),
                ("RELEASED_BY", "PolyChat-12", "Lakemont University", "MedNotes-Fed was released by Fennic Labs; … in twelve languages."),
                ("OUTPERFORMS", "VocabFree-FL", "FedAvg-Tok", "VocabFree-FL outperforms FedAvg-Tok on PolyChat-12 by 4.2 BLEU, … less data per round."),
            ],
        },
    ],
}


# ---------------------------------------------------------------------------------------
# medical (fictional patients)
# ---------------------------------------------------------------------------------------

DOMAINS["medical"] = {
    "schema": {
        "entity_types": [
            etype("Patient", "A named patient",
                  date_of_birth=prop("date"), sex=prop("string", ["female", "male", "other", "unknown"])),
            etype("Clinician", "A named doctor, nurse, pharmacist or other care provider",
                  specialty=prop("string")),
            etype("Condition", "A diagnosed disease, disorder or injury named in the record (not symptoms, not lab results)",
                  icd10_code=prop("string"), status=prop("string", ["active", "resolved", "suspected"])),
            etype("Medication", "A named drug, by its generic or brand name as written",
                  dose_mg=prop("number"), route=prop("string", ["oral", "intravenous", "subcutaneous", "inhaled", "topical"])),
            etype("Procedure", "A named operation, imaging study, endoscopy or lung-function test performed on a patient (not lab tests, not drug therapy)",
                  procedure_date=prop("date")),
            etype("Facility", "A named hospital, clinic, practice or pharmacy",
                  city=prop("string")),
        ],
        "relation_types": [
            rtype("DIAGNOSED_WITH", "Patient", "Condition", "Patient has or was diagnosed with Condition"),
            rtype("TAKES", "Patient", "Medication", "Patient takes, receives or is prescribed Medication"),
            rtype("PRESCRIBED", "Clinician", "Medication", "Clinician prescribed or started Medication"),
            rtype("TREATS", "Medication", "Condition", "Medication is given for Condition, as the text states"),
            rtype("UNDERWENT", "Patient", "Procedure", "Patient underwent Procedure"),
            rtype("PERFORMED", "Clinician", "Procedure", "Clinician performed Procedure"),
            rtype("WORKS_AT", "Clinician", "Facility", "Clinician works at Facility"),
            rtype("SEEN_AT", "Patient", "Facility", "Patient was admitted to, treated at or seen at Facility"),
        ],
    },
    "docs": [
        {
            "n": 1, "ext": "txt",
            "text": """\
DISCHARGE SUMMARY
Patient: Elliot Marsh    DOB: 1961-04-18    MRN: 448-201
Hospital: St. Brigid General Hospital, ward 6B
Admitted: 2026-08-02    Discharged: 2026-08-07
Attending: Dr. Naomi Castell, Cardiology, St. Brigid General Hospital

Diagnoses
Elliot Marsh was admitted to St. Brigid General Hospital with chest pain and was diagnosed with non-ST elevation myocardial infarction. He also has type 2 diabetes, first diagnosed in 2015.

Hospital course
On 2026-08-03 Mr. Marsh underwent coronary angiography and percutaneous coronary intervention, both performed by Dr. Rafael Oduya. A single stent was placed in the left anterior descending artery. Recovery was uneventful and he walked the ward corridor on day two.

Medication
Dr. Naomi Castell started ticagrelor for the myocardial infarction. Metformin is continued for type 2 diabetes at the same dose.
Discharge medications for Mr. Marsh:
- aspirin 81 mg once daily
- ticagrelor 90 mg twice daily
- metformin 500 mg twice daily

Follow-up
Dr. Priya Raman, an endocrinologist at Linden Street Clinic, will review his type 2 diabetes in four weeks. He should avoid heavy lifting for one week and return at once if chest pain recurs.
""",
            "entities": [
                ("Patient", "Elliot Marsh", ["Mr. Marsh"]),
                ("Facility", "St. Brigid General Hospital", []),
                ("Facility", "Linden Street Clinic", []),
                ("Clinician", "Naomi Castell", []),
                ("Clinician", "Rafael Oduya", []),
                ("Clinician", "Priya Raman", []),
                ("Condition", "non-ST elevation myocardial infarction", ["myocardial infarction"]),
                ("Condition", "type 2 diabetes", []),
                ("Procedure", "coronary angiography", []),
                ("Procedure", "percutaneous coronary intervention", []),
                ("Medication", "aspirin", []),
                ("Medication", "ticagrelor", []),
                ("Medication", "metformin", ["Metformin"]),
            ],
            "relations": [
                ("WORKS_AT", "Naomi Castell", "St. Brigid General Hospital", "Attending: Dr. Naomi Castell, Cardiology, St. Brigid General Hospital"),
                ("SEEN_AT", "Elliot Marsh", "St. Brigid General Hospital", "Elliot Marsh was admitted to St. Brigid General Hospital with chest pain and was diagnosed with non-ST elevation myocardial infarction."),
                ("DIAGNOSED_WITH", "Elliot Marsh", "non-ST elevation myocardial infarction", "Elliot Marsh was admitted to St. Brigid General Hospital with chest pain and was diagnosed with non-ST elevation myocardial infarction."),
                ("DIAGNOSED_WITH", "Elliot Marsh", "type 2 diabetes", "Elliot Marsh was admitted to St. Brigid General Hospital … first diagnosed in 2015."),
                ("UNDERWENT", "Elliot Marsh", "coronary angiography", "On 2026-08-03 Mr. Marsh underwent … performed by Dr. Rafael Oduya."),
                ("UNDERWENT", "Elliot Marsh", "percutaneous coronary intervention", "On 2026-08-03 Mr. Marsh underwent … performed by Dr. Rafael Oduya."),
                ("PERFORMED", "Rafael Oduya", "coronary angiography", "On 2026-08-03 Mr. Marsh underwent … performed by Dr. Rafael Oduya."),
                ("PERFORMED", "Rafael Oduya", "percutaneous coronary intervention", "On 2026-08-03 Mr. Marsh underwent … performed by Dr. Rafael Oduya."),
                ("PRESCRIBED", "Naomi Castell", "ticagrelor", "Dr. Naomi Castell started ticagrelor for the myocardial infarction."),
                ("TREATS", "ticagrelor", "non-ST elevation myocardial infarction", "Dr. Naomi Castell started ticagrelor for the myocardial infarction."),
                ("TREATS", "metformin", "type 2 diabetes", "Metformin is continued for type 2 diabetes at the same dose."),
                ("TAKES", "Elliot Marsh", "aspirin", "Discharge medications for Mr. Marsh: … - metformin 500 mg twice daily"),
                ("TAKES", "Elliot Marsh", "ticagrelor", "Discharge medications for Mr. Marsh: … - metformin 500 mg twice daily"),
                ("TAKES", "Elliot Marsh", "metformin", "Discharge medications for Mr. Marsh: … - metformin 500 mg twice daily"),
                ("WORKS_AT", "Priya Raman", "Linden Street Clinic", "Dr. Priya Raman, an endocrinologist at Linden Street Clinic, will review his type 2 diabetes in four weeks."),
            ],
        },
        {
            "n": 2, "ext": "md",
            "text": """\
# Clinic note - Harbourview Family Practice

**Patient:** Amelia Tran (DOB 1994-11-02)
**Seen by:** Dr. Jonah Pell, family physician at Harbourview Family Practice
**Date:** 2026-10-14

## Subjective
Ms. Tran reports wheeze at night three times a week for the past month, worse after running outdoors. She has asthma, diagnosed in childhood, and seasonal allergic rhinitis. She does not smoke.

## Objective
Mild expiratory wheeze on both sides. Ms. Tran's spirometry was performed today by nurse Kofi Mensah; FEV1 was 78% of predicted and improved by 14% after a bronchodilator.

## Assessment
1. Asthma, partly controlled.
2. Seasonal allergic rhinitis, stable.

## Plan
- Dr. Jonah Pell prescribed Ms. Tran budesonide-formoterol 200/6, two puffs twice daily, for asthma.
- Ms. Tran will continue cetirizine 10 mg daily for seasonal allergic rhinitis.
- Inhaler technique reviewed; written asthma action plan given.
- If symptoms are not better in 6 weeks, refer to Dr. Leah Okafor, a pulmonologist at Westmere Lung Centre.
""",
            "entities": [
                ("Facility", "Harbourview Family Practice", []),
                ("Facility", "Westmere Lung Centre", []),
                ("Patient", "Amelia Tran", ["Ms. Tran"]),
                ("Clinician", "Jonah Pell", []),
                ("Clinician", "Kofi Mensah", []),
                ("Clinician", "Leah Okafor", []),
                ("Condition", "asthma", ["Asthma"]),
                ("Condition", "seasonal allergic rhinitis", ["Seasonal allergic rhinitis"]),
                ("Procedure", "spirometry", []),
                ("Medication", "budesonide-formoterol", []),
                ("Medication", "cetirizine", []),
            ],
            "relations": [
                ("SEEN_AT", "Amelia Tran", "Harbourview Family Practice", "# Clinic note - Harbourview Family Practice … family physician at Harbourview Family Practice"),
                ("WORKS_AT", "Jonah Pell", "Harbourview Family Practice", "**Seen by:** Dr. Jonah Pell, family physician at Harbourview Family Practice"),
                ("DIAGNOSED_WITH", "Amelia Tran", "asthma", "Ms. Tran reports wheeze at night … and seasonal allergic rhinitis."),
                ("DIAGNOSED_WITH", "Amelia Tran", "seasonal allergic rhinitis", "Ms. Tran reports wheeze at night … and seasonal allergic rhinitis."),
                ("UNDERWENT", "Amelia Tran", "spirometry", "Ms. Tran's spirometry was performed today by nurse Kofi Mensah; … after a bronchodilator."),
                ("PERFORMED", "Kofi Mensah", "spirometry", "Ms. Tran's spirometry was performed today by nurse Kofi Mensah; … after a bronchodilator."),
                ("PRESCRIBED", "Jonah Pell", "budesonide-formoterol", "- Dr. Jonah Pell prescribed Ms. Tran budesonide-formoterol 200/6, two puffs twice daily, for asthma."),
                ("TAKES", "Amelia Tran", "budesonide-formoterol", "- Dr. Jonah Pell prescribed Ms. Tran budesonide-formoterol 200/6, two puffs twice daily, for asthma."),
                ("TREATS", "budesonide-formoterol", "asthma", "- Dr. Jonah Pell prescribed Ms. Tran budesonide-formoterol 200/6, two puffs twice daily, for asthma."),
                ("TAKES", "Amelia Tran", "cetirizine", "- Ms. Tran will continue cetirizine 10 mg daily for seasonal allergic rhinitis."),
                ("TREATS", "cetirizine", "seasonal allergic rhinitis", "- Ms. Tran will continue cetirizine 10 mg daily for seasonal allergic rhinitis."),
                ("WORKS_AT", "Leah Okafor", "Westmere Lung Centre", "- If symptoms are not better in 6 weeks, refer to Dr. Leah Okafor, a pulmonologist at Westmere Lung Centre."),
            ],
        },
        {
            "n": 3, "ext": "txt",
            "text": """\
PRESCRIPTION RECORD
Pharmacy: Calder Row Pharmacy
Prescriber: Dr. Simone Achterberg, Northfield Rheumatology Clinic
Patient: Gregor Lindqvist, born 1958-02-27
Diagnosis: rheumatoid arthritis (since 2019)

Prescribed by Dr. Simone Achterberg for Gregor Lindqvist:
Rx 1  methotrexate 15 mg once weekly, oral    for rheumatoid arthritis
Rx 2  folic acid 5 mg once weekly, oral       taken the day after methotrexate

Pharmacist note
Hana Ruiz, pharmacist at Calder Row Pharmacy, reviewed the record on 2026-09-08. Mr. Lindqvist also has hypertension and takes amlodipine 5 mg daily for it, prescribed by his GP, Dr. Owen Fairley. No interaction between methotrexate and amlodipine was found. Mr. Lindqvist had a baseline chest X-ray at Northfield Rheumatology Clinic on 2026-09-01 before methotrexate was started.

Counselling given: avoid alcohol, report mouth ulcers or fever at once, and attend monthly blood tests for the first three months. The patient was given a printed dosing calendar because the weekly schedule is easy to get wrong.
""",
            "entities": [
                ("Facility", "Calder Row Pharmacy", []),
                ("Facility", "Northfield Rheumatology Clinic", []),
                ("Clinician", "Simone Achterberg", []),
                ("Clinician", "Hana Ruiz", []),
                ("Clinician", "Owen Fairley", []),
                ("Patient", "Gregor Lindqvist", ["Mr. Lindqvist"]),
                ("Condition", "rheumatoid arthritis", []),
                ("Condition", "hypertension", []),
                ("Medication", "methotrexate", []),
                ("Medication", "folic acid", []),
                ("Medication", "amlodipine", []),
                ("Procedure", "chest X-ray", []),
            ],
            "relations": [
                ("WORKS_AT", "Simone Achterberg", "Northfield Rheumatology Clinic", "Prescriber: Dr. Simone Achterberg, Northfield Rheumatology Clinic"),
                ("DIAGNOSED_WITH", "Gregor Lindqvist", "rheumatoid arthritis", "Patient: Gregor Lindqvist, born 1958-02-27 … Diagnosis: rheumatoid arthritis (since 2019)"),
                ("PRESCRIBED", "Simone Achterberg", "methotrexate", "Prescribed by Dr. Simone Achterberg for Gregor Lindqvist: … taken the day after methotrexate"),
                ("PRESCRIBED", "Simone Achterberg", "folic acid", "Prescribed by Dr. Simone Achterberg for Gregor Lindqvist: … taken the day after methotrexate"),
                ("TAKES", "Gregor Lindqvist", "methotrexate", "Prescribed by Dr. Simone Achterberg for Gregor Lindqvist: … taken the day after methotrexate"),
                ("TAKES", "Gregor Lindqvist", "folic acid", "Prescribed by Dr. Simone Achterberg for Gregor Lindqvist: … taken the day after methotrexate"),
                ("TREATS", "methotrexate", "rheumatoid arthritis", "Rx 1  methotrexate 15 mg once weekly, oral    for rheumatoid arthritis"),
                ("WORKS_AT", "Hana Ruiz", "Calder Row Pharmacy", "Hana Ruiz, pharmacist at Calder Row Pharmacy, reviewed the record on 2026-09-08."),
                ("DIAGNOSED_WITH", "Gregor Lindqvist", "hypertension", "Mr. Lindqvist also has hypertension and takes amlodipine 5 mg daily for it, prescribed by his GP, Dr. Owen Fairley."),
                ("TAKES", "Gregor Lindqvist", "amlodipine", "Mr. Lindqvist also has hypertension and takes amlodipine 5 mg daily for it, prescribed by his GP, Dr. Owen Fairley."),
                ("TREATS", "amlodipine", "hypertension", "Mr. Lindqvist also has hypertension and takes amlodipine 5 mg daily for it, prescribed by his GP, Dr. Owen Fairley."),
                ("PRESCRIBED", "Owen Fairley", "amlodipine", "Mr. Lindqvist also has hypertension and takes amlodipine 5 mg daily for it, prescribed by his GP, Dr. Owen Fairley."),
                ("UNDERWENT", "Gregor Lindqvist", "chest X-ray", "Mr. Lindqvist had a baseline chest X-ray at Northfield Rheumatology Clinic on 2026-09-01 before methotrexate was started."),
                ("SEEN_AT", "Gregor Lindqvist", "Northfield Rheumatology Clinic", "Mr. Lindqvist had a baseline chest X-ray at Northfield Rheumatology Clinic on 2026-09-01 before methotrexate was started."),
            ],
        },
        {
            "n": 4, "ext": "txt",
            "text": """\
퇴원 요약지

환자: 정미숙 (1957년 3월 9일생, 여)
병원: 서울한마음병원 소화기내과 병동
입원일: 2026년 9월 14일 / 퇴원일: 2026년 9월 19일
주치의: 강태훈 (서울한마음병원 소화기내과)

진단
정미숙 환자는 상복부 통증으로 서울한마음병원에 입원하였으며, 급성 담낭염으로 진단되었다. 환자는 고혈압과 골다공증도 앓고 있다.

경과
9월 15일 정미숙 환자는 복강경 담낭절제술을 받았다. 수술은 외과 윤재석 교수가 집도하였으며, 출혈이나 합병증은 없었다. 수술 후 이틀째부터 미음을 시작했고 통증은 빠르게 줄었다. 입원 당시 체온은 38.2도였고 백혈구 수치가 높았으나, 항생제 투여 이틀 만에 정상 범위로 돌아왔다.

약물
강태훈 주치의는 급성 담낭염 치료를 위해 세프트리악손을 처방하였으며, 정미숙 환자는 입원 기간 동안 이를 정맥으로 투여받았다. 정미숙 환자는 고혈압 때문에 기존에 복용하던 암로디핀을 계속 복용하며, 골다공증 치료제인 알렌드로네이트도 계속 복용한다.

퇴원 후 계획
퇴원 2주 뒤 외래에서 수술 상처를 확인하고, 혈액 검사로 염증 수치를 다시 본다. 기름진 음식은 한 달간 피하도록 안내하였고, 열이 나거나 복통이 다시 생기면 바로 응급실로 오도록 설명하였다.

퇴원 시 활력 징후는 안정적이었고, 식사는 일반식으로 바꾸었다. 수술 부위 소독은 집에서 하루 한 번 하도록 교육하였으며, 샤워는 퇴원 사흘 뒤부터 가능하다고 안내하였다. 보호자인 딸에게도 같은 내용을 설명하였고, 복용하는 약은 모두 아침 식후에 먹도록 시간을 맞추었다.

환자 교육
담낭을 떼어 낸 뒤에는 한동안 기름진 음식을 먹으면 설사가 생길 수 있다는 점을 설명하였다. 식사량은 조금씩 늘리고, 하루 세 끼를 규칙적으로 먹도록 권하였다. 혼자 사는 환자이므로 퇴원 첫 주에는 가족이 하루 한 번 상태를 확인하기로 하였고, 복약 수첩에 약 이름과 복용 시간을 적어 주었다. 다음 외래 예약은 원무과에서 문자로 다시 안내한다.
""",
            "entities": [
                ("Patient", "정미숙", []),
                ("Facility", "서울한마음병원", []),
                ("Clinician", "강태훈", []),
                ("Clinician", "윤재석", []),
                ("Condition", "급성 담낭염", []),
                ("Condition", "고혈압", []),
                ("Condition", "골다공증", []),
                ("Procedure", "복강경 담낭절제술", []),
                ("Medication", "세프트리악손", []),
                ("Medication", "암로디핀", []),
                ("Medication", "알렌드로네이트", []),
            ],
            "relations": [
                ("WORKS_AT", "강태훈", "서울한마음병원", "주치의: 강태훈 (서울한마음병원 소화기내과)"),
                ("SEEN_AT", "정미숙", "서울한마음병원", "정미숙 환자는 상복부 통증으로 서울한마음병원에 입원하였으며, 급성 담낭염으로 진단되었다."),
                ("DIAGNOSED_WITH", "정미숙", "급성 담낭염", "정미숙 환자는 상복부 통증으로 서울한마음병원에 입원하였으며, 급성 담낭염으로 진단되었다."),
                ("DIAGNOSED_WITH", "정미숙", "고혈압", "정미숙 환자는 상복부 통증으로 … 골다공증도 앓고 있다."),
                ("DIAGNOSED_WITH", "정미숙", "골다공증", "정미숙 환자는 상복부 통증으로 … 골다공증도 앓고 있다."),
                ("UNDERWENT", "정미숙", "복강경 담낭절제술", "9월 15일 정미숙 환자는 복강경 담낭절제술을 받았다."),
                ("PERFORMED", "윤재석", "복강경 담낭절제술", "9월 15일 정미숙 환자는 복강경 담낭절제술을 받았다. … 합병증은 없었다."),
                ("PRESCRIBED", "강태훈", "세프트리악손", "강태훈 주치의는 급성 담낭염 치료를 위해 세프트리악손을 처방하였으며, … 정맥으로 투여받았다."),
                ("TREATS", "세프트리악손", "급성 담낭염", "강태훈 주치의는 급성 담낭염 치료를 위해 세프트리악손을 처방하였으며, … 정맥으로 투여받았다."),
                ("TAKES", "정미숙", "세프트리악손", "강태훈 주치의는 급성 담낭염 치료를 위해 세프트리악손을 처방하였으며, … 정맥으로 투여받았다."),
                ("TAKES", "정미숙", "암로디핀", "정미숙 환자는 고혈압 때문에 … 계속 복용한다."),
                ("TREATS", "암로디핀", "고혈압", "정미숙 환자는 고혈압 때문에 … 계속 복용한다."),
                ("TAKES", "정미숙", "알렌드로네이트", "정미숙 환자는 고혈압 때문에 … 계속 복용한다."),
                ("TREATS", "알렌드로네이트", "골다공증", "정미숙 환자는 고혈압 때문에 … 계속 복용한다."),
            ],
        },
        {
            "n": 5, "ext": "md",
            "text": """\
# Oncology clinic letter

**To:** Dr. Martin Kessler, Brookfield Family Medicine
**From:** Dr. Ayesha Qureshi, Medical Oncology, Riverside Cancer Institute
**Re:** Thomas Avery, born 1969-07-30

Dear Dr. Kessler,

I saw Thomas Avery at Riverside Cancer Institute on 2 December 2026. Mr. Avery was diagnosed with stage II colon adenocarcinoma in September. He underwent laparoscopic right hemicolectomy on 18 September; the operation was performed by Dr. Lucia Ferraz. Pathology showed clear margins and no cancer in 14 lymph nodes.

I have started Mr. Avery on capecitabine for colon adenocarcinoma, eight cycles of three weeks each. He understands the common side effects and has a direct number for the chemotherapy unit.

Mr. Avery's atrial fibrillation is treated with apixaban, which Dr. Kessler prescribed in 2023. Because capecitabine can raise bleeding risk with anticoagulants, we will check his blood counts before each cycle. Please do not change the apixaban dose without speaking to us first.

Kind regards,
Ayesha Qureshi
""",
            "entities": [
                ("Clinician", "Martin Kessler", ["Kessler"]),
                ("Facility", "Brookfield Family Medicine", []),
                ("Clinician", "Ayesha Qureshi", []),
                ("Facility", "Riverside Cancer Institute", []),
                ("Patient", "Thomas Avery", ["Mr. Avery"]),
                ("Condition", "stage II colon adenocarcinoma", ["colon adenocarcinoma"]),
                ("Procedure", "laparoscopic right hemicolectomy", []),
                ("Clinician", "Lucia Ferraz", []),
                ("Medication", "capecitabine", []),
                ("Condition", "atrial fibrillation", []),
                ("Medication", "apixaban", []),
            ],
            "relations": [
                ("WORKS_AT", "Martin Kessler", "Brookfield Family Medicine", "**To:** Dr. Martin Kessler, Brookfield Family Medicine"),
                ("WORKS_AT", "Ayesha Qureshi", "Riverside Cancer Institute", "**From:** Dr. Ayesha Qureshi, Medical Oncology, Riverside Cancer Institute"),
                ("SEEN_AT", "Thomas Avery", "Riverside Cancer Institute", "I saw Thomas Avery at Riverside Cancer Institute on 2 December 2026."),
                ("DIAGNOSED_WITH", "Thomas Avery", "stage II colon adenocarcinoma", "Mr. Avery was diagnosed with stage II colon adenocarcinoma in September."),
                ("UNDERWENT", "Thomas Avery", "laparoscopic right hemicolectomy", "Mr. Avery was diagnosed with … performed by Dr. Lucia Ferraz."),
                ("PERFORMED", "Lucia Ferraz", "laparoscopic right hemicolectomy", "He underwent laparoscopic right hemicolectomy on 18 September; the operation was performed by Dr. Lucia Ferraz."),
                ("PRESCRIBED", "Ayesha Qureshi", "capecitabine", "I have started Mr. Avery on capecitabine for colon adenocarcinoma, eight cycles of three weeks each.", SELF),
                ("TAKES", "Thomas Avery", "capecitabine", "I have started Mr. Avery on capecitabine for colon adenocarcinoma, eight cycles of three weeks each."),
                ("TREATS", "capecitabine", "stage II colon adenocarcinoma", "I have started Mr. Avery on capecitabine for colon adenocarcinoma, eight cycles of three weeks each."),
                ("DIAGNOSED_WITH", "Thomas Avery", "atrial fibrillation", "Mr. Avery's atrial fibrillation is treated with apixaban, which Dr. Kessler prescribed in 2023."),
                ("TAKES", "Thomas Avery", "apixaban", "Mr. Avery's atrial fibrillation is treated with apixaban, which Dr. Kessler prescribed in 2023."),
                ("TREATS", "apixaban", "atrial fibrillation", "Mr. Avery's atrial fibrillation is treated with apixaban, which Dr. Kessler prescribed in 2023."),
                ("PRESCRIBED", "Martin Kessler", "apixaban", "Mr. Avery's atrial fibrillation is treated with apixaban, which Dr. Kessler prescribed in 2023."),
            ],
        },
        {
            "n": 6, "ext": "txt",
            "text": """\
WARD 4 HANDOVER - night shift, 2026-11-20
Kingsgate Community Hospital
Charge nurse: Bethany Cole, Kingsgate Community Hospital

Bed 2 - Harold Finch-Ito, 81
Admitted to Kingsgate Community Hospital on 2026-11-18 with community-acquired pneumonia. Mr. Finch-Ito also has chronic obstructive pulmonary disease. Dr. Imran Shah prescribed amoxicillin-clavulanate for the pneumonia; Mr. Finch-Ito received the third dose at 22:00. Saturation 93% on room air. Encourage fluids and sit him up for meals.

Bed 5 - Rosa Delacroix, 67
Rosa Delacroix was admitted to Kingsgate Community Hospital on 2026-11-19 with cellulitis of the left leg. She also has type 2 diabetes. Dr. Imran Shah prescribed her oral cephalexin for cellulitis after two days of improvement. Ms. Delacroix continues insulin glargine 18 units at night for type 2 diabetes. Leg elevated; redness marked with pen at 18:00.

Overnight tasks
- Bed 2: repeat observations every four hours.
- Bed 5: capillary glucose before breakfast; call the on-call doctor if above 15 mmol/L.
""",
            "entities": [
                ("Facility", "Kingsgate Community Hospital", []),
                ("Clinician", "Bethany Cole", []),
                ("Patient", "Harold Finch-Ito", ["Mr. Finch-Ito"]),
                ("Condition", "community-acquired pneumonia", ["pneumonia"]),
                ("Condition", "chronic obstructive pulmonary disease", []),
                ("Clinician", "Imran Shah", []),
                ("Medication", "amoxicillin-clavulanate", []),
                ("Patient", "Rosa Delacroix", ["Ms. Delacroix"]),
                ("Condition", "cellulitis of the left leg", ["cellulitis"]),
                ("Condition", "type 2 diabetes", []),
                ("Medication", "cephalexin", []),
                ("Medication", "insulin glargine", []),
            ],
            "relations": [
                ("WORKS_AT", "Bethany Cole", "Kingsgate Community Hospital", "Charge nurse: Bethany Cole, Kingsgate Community Hospital"),
                ("SEEN_AT", "Harold Finch-Ito", "Kingsgate Community Hospital", "Bed 2 - Harold Finch-Ito, 81 … with community-acquired pneumonia."),
                ("DIAGNOSED_WITH", "Harold Finch-Ito", "community-acquired pneumonia", "Bed 2 - Harold Finch-Ito, 81 … with community-acquired pneumonia."),
                ("DIAGNOSED_WITH", "Harold Finch-Ito", "chronic obstructive pulmonary disease", "Mr. Finch-Ito also has chronic obstructive pulmonary disease."),
                ("PRESCRIBED", "Imran Shah", "amoxicillin-clavulanate", "Dr. Imran Shah prescribed amoxicillin-clavulanate for the pneumonia; Mr. Finch-Ito received the third dose at 22:00."),
                ("TREATS", "amoxicillin-clavulanate", "community-acquired pneumonia", "Dr. Imran Shah prescribed amoxicillin-clavulanate for the pneumonia; Mr. Finch-Ito received the third dose at 22:00."),
                ("TAKES", "Harold Finch-Ito", "amoxicillin-clavulanate", "Dr. Imran Shah prescribed amoxicillin-clavulanate for the pneumonia; Mr. Finch-Ito received the third dose at 22:00."),
                ("SEEN_AT", "Rosa Delacroix", "Kingsgate Community Hospital", "Rosa Delacroix was admitted to Kingsgate Community Hospital on 2026-11-19 with cellulitis of the left leg."),
                ("DIAGNOSED_WITH", "Rosa Delacroix", "cellulitis of the left leg", "Rosa Delacroix was admitted to Kingsgate Community Hospital on 2026-11-19 with cellulitis of the left leg."),
                ("DIAGNOSED_WITH", "Rosa Delacroix", "type 2 diabetes", "Rosa Delacroix was admitted to Kingsgate Community Hospital … She also has type 2 diabetes."),
                ("PRESCRIBED", "Imran Shah", "cephalexin", "Dr. Imran Shah prescribed her oral cephalexin for cellulitis after two days of improvement."),
                ("TREATS", "cephalexin", "cellulitis of the left leg", "Dr. Imran Shah prescribed her oral cephalexin for cellulitis after two days of improvement."),
                ("TAKES", "Rosa Delacroix", "cephalexin", "Rosa Delacroix was admitted to Kingsgate Community Hospital … for cellulitis after two days of improvement."),
                ("TAKES", "Rosa Delacroix", "insulin glargine", "Ms. Delacroix continues insulin glargine 18 units at night for type 2 diabetes."),
                ("TREATS", "insulin glargine", "type 2 diabetes", "Ms. Delacroix continues insulin glargine 18 units at night for type 2 diabetes."),
            ],
        },
    ],
}


# ---------------------------------------------------------------------------------------
# meetings
# ---------------------------------------------------------------------------------------

DOMAINS["meetings"] = {
    "schema": {
        "entity_types": [
            etype("Meeting", "A named meeting, review, stand-up, retrospective or workshop",
                  meeting_date=prop("date"), meeting_kind=prop("string", ["standup", "review", "planning", "retrospective", "workshop", "other"])),
            etype("Participant", "A named person mentioned in the notes, whether present or not",
                  role=prop("string")),
            etype("Team", "A named team, squad, guild, department or company",
                  department=prop("string")),
            etype("Project", "A named project, product or initiative",
                  status=prop("string", ["planned", "active", "paused", "done"])),
            etype("Decision", "A recorded decision, named by its label and text as written, e.g. 'Decision D2: pause Ledger Sync'"),
            etype("ActionItem", "A recorded action item, named by its label (and text, when written with the label) as written, e.g. 'AI-3: migrate billing exports'",
                  due_date=prop("date"), status=prop("string", ["open", "in_progress", "done", "blocked"])),
        ],
        "relation_types": [
            rtype("ATTENDED", "Participant", "Meeting", "Participant was present at Meeting (the chair included)"),
            rtype("CHAIRED", "Participant", "Meeting", "Participant chaired or facilitated Meeting"),
            rtype("MEMBER_OF", "Participant", "Team", "Participant is a member or lead of Team"),
            rtype("OWNS", "Team", "Project", "Team owns or runs Project"),
            rtype("CONCERNS", "Decision", "Project", "Decision is about Project"),
            rtype("ASSIGNED_TO", "ActionItem", "Participant", "ActionItem is assigned to (owned by) Participant"),
            rtype("ACTION_FOR", "ActionItem", "Project", "ActionItem is work for Project"),
        ],
    },
    "docs": [
        {
            "n": 1, "ext": "md",
            "text": """\
# Q4 Platform Planning - minutes

**Date:** 2026-10-05
**Chair:** Leona Fischer
**Present:** Leona Fischer, Dev Malhotra, Tomasz Wilk
**Absent:** Ines Duarte

## Context
Leona Fischer and Dev Malhotra are members of the Platform Team. Tomasz Wilk is a member of the Billing Team and joined for the Ledger Sync item. The Platform Team owns Project Atlas, and the Billing Team owns Ledger Sync.

## Decisions
- Decision D1: move Project Atlas to the new cluster in Q1. The cost review showed a 22% saving over two years.
- Decision D2: pause Ledger Sync until the external audit closes.

## Action items
- AI-1: draft the Atlas migration plan - owner Dev Malhotra, due 2026-10-19 (Project Atlas)
- AI-2: tell finance about the Ledger Sync pause - owner Tomasz Wilk, due 2026-10-09 (Ledger Sync)

## Next meeting
2026-10-19. Ines Duarte will be asked to review AI-1 before then, since she wrote the original cluster sizing.
""",
            "entities": [
                ("Meeting", "Q4 Platform Planning", []),
                ("Participant", "Leona Fischer", []),
                ("Participant", "Dev Malhotra", []),
                ("Participant", "Tomasz Wilk", []),
                ("Participant", "Ines Duarte", []),
                ("Team", "Platform Team", []),
                ("Team", "Billing Team", []),
                ("Project", "Project Atlas", []),
                ("Project", "Ledger Sync", []),
                ("Decision", "Decision D1: move Project Atlas to the new cluster in Q1", []),
                ("Decision", "Decision D2: pause Ledger Sync until the external audit closes", []),
                ("ActionItem", "AI-1: draft the Atlas migration plan", ["AI-1"]),
                ("ActionItem", "AI-2: tell finance about the Ledger Sync pause", []),
            ],
            "relations": [
                ("CHAIRED", "Leona Fischer", "Q4 Platform Planning", "# Q4 Platform Planning - minutes … **Chair:** Leona Fischer"),
                ("ATTENDED", "Leona Fischer", "Q4 Platform Planning", "# Q4 Platform Planning - minutes … **Present:** Leona Fischer, Dev Malhotra, Tomasz Wilk"),
                ("ATTENDED", "Dev Malhotra", "Q4 Platform Planning", "# Q4 Platform Planning - minutes … **Present:** Leona Fischer, Dev Malhotra, Tomasz Wilk"),
                ("ATTENDED", "Tomasz Wilk", "Q4 Platform Planning", "# Q4 Platform Planning - minutes … **Present:** Leona Fischer, Dev Malhotra, Tomasz Wilk"),
                ("MEMBER_OF", "Leona Fischer", "Platform Team", "Leona Fischer and Dev Malhotra are members of the Platform Team."),
                ("MEMBER_OF", "Dev Malhotra", "Platform Team", "Leona Fischer and Dev Malhotra are members of the Platform Team."),
                ("MEMBER_OF", "Tomasz Wilk", "Billing Team", "Tomasz Wilk is a member of the Billing Team and joined for the Ledger Sync item."),
                ("OWNS", "Platform Team", "Project Atlas", "The Platform Team owns Project Atlas, and the Billing Team owns Ledger Sync."),
                ("OWNS", "Billing Team", "Ledger Sync", "The Platform Team owns Project Atlas, and the Billing Team owns Ledger Sync."),
                ("CONCERNS", "Decision D1: move Project Atlas to the new cluster in Q1", "Project Atlas", "- Decision D1: move Project Atlas to the new cluster in Q1."),
                ("CONCERNS", "Decision D2: pause Ledger Sync until the external audit closes", "Ledger Sync", "- Decision D2: pause Ledger Sync until the external audit closes."),
                ("ASSIGNED_TO", "AI-1: draft the Atlas migration plan", "Dev Malhotra", "- AI-1: draft the Atlas migration plan - owner Dev Malhotra, due 2026-10-19 (Project Atlas)"),
                ("ACTION_FOR", "AI-1: draft the Atlas migration plan", "Project Atlas", "- AI-1: draft the Atlas migration plan - owner Dev Malhotra, due 2026-10-19 (Project Atlas)"),
                ("ASSIGNED_TO", "AI-2: tell finance about the Ledger Sync pause", "Tomasz Wilk", "- AI-2: tell finance about the Ledger Sync pause - owner Tomasz Wilk, due 2026-10-09 (Ledger Sync)"),
                ("ACTION_FOR", "AI-2: tell finance about the Ledger Sync pause", "Ledger Sync", "- AI-2: tell finance about the Ledger Sync pause - owner Tomasz Wilk, due 2026-10-09 (Ledger Sync)"),
            ],
        },
        {
            "n": 2, "ext": "txt",
            "text": """\
Mobile Squad stand-up - Tuesday 3 November 2026
Facilitator: Owen Price
Attendees: Owen Price, Sakura Mori, Greta Lund
Absent: Bilal Haddad (out this week)

Owen Price, Sakura Mori and Bilal Haddad are on the Mobile Squad. Greta Lund is a member of the Design Guild and joined to review screens. The Mobile Squad owns Project Kite; Halo Web is owned by the Web Platform Team.

Updates
Sakura Mori reported that offline mode for Project Kite is blocked by the sync library, which drops edits made on two devices at once. She took over AI-7: fix offline sync conflicts in Project Kite from Bilal Haddad.

Greta Lund showed the new onboarding screens. Both squads liked the shorter sign-up form, and nobody objected to dropping the tutorial carousel.

Decision 4: Halo Web ships its new onboarding in December.

Action items
AI-7: fix offline sync conflicts in Project Kite - Sakura Mori - due Friday
AI-8: write the onboarding release notes - Greta Lund - due 1 December (Halo Web)
""",
            "entities": [
                ("Meeting", "Mobile Squad stand-up", []),
                ("Participant", "Owen Price", []),
                ("Participant", "Sakura Mori", []),
                ("Participant", "Greta Lund", []),
                ("Participant", "Bilal Haddad", []),
                ("Team", "Mobile Squad", []),
                ("Team", "Design Guild", []),
                ("Team", "Web Platform Team", []),
                ("Project", "Project Kite", []),
                ("Project", "Halo Web", []),
                ("Decision", "Decision 4: Halo Web ships its new onboarding in December", []),
                ("ActionItem", "AI-7: fix offline sync conflicts in Project Kite", []),
                ("ActionItem", "AI-8: write the onboarding release notes", []),
            ],
            "relations": [
                ("CHAIRED", "Owen Price", "Mobile Squad stand-up", "Mobile Squad stand-up - Tuesday 3 November 2026 … Facilitator: Owen Price"),
                ("ATTENDED", "Owen Price", "Mobile Squad stand-up", "Mobile Squad stand-up - Tuesday 3 November 2026 … Attendees: Owen Price, Sakura Mori, Greta Lund"),
                ("ATTENDED", "Sakura Mori", "Mobile Squad stand-up", "Mobile Squad stand-up - Tuesday 3 November 2026 … Attendees: Owen Price, Sakura Mori, Greta Lund"),
                ("ATTENDED", "Greta Lund", "Mobile Squad stand-up", "Mobile Squad stand-up - Tuesday 3 November 2026 … Attendees: Owen Price, Sakura Mori, Greta Lund"),
                ("MEMBER_OF", "Owen Price", "Mobile Squad", "Owen Price, Sakura Mori and Bilal Haddad are on the Mobile Squad."),
                ("MEMBER_OF", "Sakura Mori", "Mobile Squad", "Owen Price, Sakura Mori and Bilal Haddad are on the Mobile Squad."),
                ("MEMBER_OF", "Bilal Haddad", "Mobile Squad", "Owen Price, Sakura Mori and Bilal Haddad are on the Mobile Squad."),
                ("MEMBER_OF", "Greta Lund", "Design Guild", "Greta Lund is a member of the Design Guild and joined to review screens."),
                ("OWNS", "Mobile Squad", "Project Kite", "The Mobile Squad owns Project Kite; Halo Web is owned by the Web Platform Team."),
                ("OWNS", "Web Platform Team", "Halo Web", "The Mobile Squad owns Project Kite; Halo Web is owned by the Web Platform Team."),
                ("ASSIGNED_TO", "AI-7: fix offline sync conflicts in Project Kite", "Sakura Mori", "Sakura Mori reported that offline mode … from Bilal Haddad."),
                ("ACTION_FOR", "AI-7: fix offline sync conflicts in Project Kite", "Project Kite", "She took over AI-7: fix offline sync conflicts in Project Kite from Bilal Haddad."),
                ("CONCERNS", "Decision 4: Halo Web ships its new onboarding in December", "Halo Web", "Decision 4: Halo Web ships its new onboarding in December."),
                ("ASSIGNED_TO", "AI-8: write the onboarding release notes", "Greta Lund", "AI-8: write the onboarding release notes - Greta Lund - due 1 December (Halo Web)"),
                ("ACTION_FOR", "AI-8: write the onboarding release notes", "Halo Web", "AI-8: write the onboarding release notes - Greta Lund - due 1 December (Halo Web)"),
            ],
        },
        {
            "n": 3, "ext": "txt",
            "text": """\
DATA GOVERNANCE - MINUTES
Meeting: November Data Governance Review, 12 November 2026
Chaired by: Margaret Osei (Chief Data Officer)
Present: Margaret Osei, Raul Montes, Fiona Blake, Nora Elling (observer)

1. Log retention
Raul Montes, who heads the Security Office, presented the proposal to shorten log retention to 90 days. Project Beacon is run by the Security Office. Decision SC-11: adopt 90-day log retention for Project Beacon was approved without objection.

2. Data catalog
Fiona Blake, lead of the Analytics Guild, reported that Project Lantern has catalogued 1,400 tables so far. Project Lantern is owned by the Analytics Guild. Decision SC-12: Project Lantern becomes the system of record for dataset owners. Nora Elling asked how disputes over ownership will be settled; this will be covered next month.

3. Actions
SC-A1: publish the retention runbook (Project Beacon) - owner Raul Montes - due 2026-11-30
SC-A2: tag all personal-data tables in Project Lantern - owner Fiona Blake - due 2026-12-15

Next review: 10 December 2026.
""",
            "entities": [
                ("Meeting", "November Data Governance Review", []),
                ("Participant", "Margaret Osei", []),
                ("Participant", "Raul Montes", []),
                ("Participant", "Fiona Blake", []),
                ("Participant", "Nora Elling", []),
                ("Team", "Security Office", []),
                ("Team", "Analytics Guild", []),
                ("Project", "Project Beacon", []),
                ("Project", "Project Lantern", []),
                ("Decision", "Decision SC-11: adopt 90-day log retention for Project Beacon", []),
                ("Decision", "Decision SC-12: Project Lantern becomes the system of record for dataset owners", []),
                ("ActionItem", "SC-A1: publish the retention runbook", []),
                ("ActionItem", "SC-A2: tag all personal-data tables in Project Lantern", []),
            ],
            "relations": [
                ("CHAIRED", "Margaret Osei", "November Data Governance Review", "Meeting: November Data Governance Review, 12 November 2026 … Chaired by: Margaret Osei (Chief Data Officer)"),
                ("ATTENDED", "Margaret Osei", "November Data Governance Review", "Meeting: November Data Governance Review, 12 November 2026 … Nora Elling (observer)"),
                ("ATTENDED", "Raul Montes", "November Data Governance Review", "Meeting: November Data Governance Review, 12 November 2026 … Nora Elling (observer)"),
                ("ATTENDED", "Fiona Blake", "November Data Governance Review", "Meeting: November Data Governance Review, 12 November 2026 … Nora Elling (observer)"),
                ("ATTENDED", "Nora Elling", "November Data Governance Review", "Meeting: November Data Governance Review, 12 November 2026 … Nora Elling (observer)"),
                ("MEMBER_OF", "Raul Montes", "Security Office", "Raul Montes, who heads the Security Office, presented the proposal to shorten log retention to 90 days."),
                ("OWNS", "Security Office", "Project Beacon", "Project Beacon is run by the Security Office."),
                ("CONCERNS", "Decision SC-11: adopt 90-day log retention for Project Beacon", "Project Beacon", "Decision SC-11: adopt 90-day log retention for Project Beacon was approved without objection."),
                ("MEMBER_OF", "Fiona Blake", "Analytics Guild", "Fiona Blake, lead of the Analytics Guild, reported that Project Lantern has catalogued 1,400 tables so far."),
                ("OWNS", "Analytics Guild", "Project Lantern", "Project Lantern is owned by the Analytics Guild."),
                ("CONCERNS", "Decision SC-12: Project Lantern becomes the system of record for dataset owners", "Project Lantern", "Decision SC-12: Project Lantern becomes the system of record for dataset owners."),
                ("ASSIGNED_TO", "SC-A1: publish the retention runbook", "Raul Montes", "SC-A1: publish the retention runbook (Project Beacon) - owner Raul Montes - due 2026-11-30"),
                ("ACTION_FOR", "SC-A1: publish the retention runbook", "Project Beacon", "SC-A1: publish the retention runbook (Project Beacon) - owner Raul Montes - due 2026-11-30"),
                ("ASSIGNED_TO", "SC-A2: tag all personal-data tables in Project Lantern", "Fiona Blake", "SC-A2: tag all personal-data tables in Project Lantern - owner Fiona Blake - due 2026-12-15"),
                ("ACTION_FOR", "SC-A2: tag all personal-data tables in Project Lantern", "Project Lantern", "SC-A2: tag all personal-data tables in Project Lantern - owner Fiona Blake - due 2026-12-15"),
            ],
        },
        {
            "n": 4, "ext": "md",
            "text": """\
# 결제팀 주간 회의록

- 회의명: 11월 2주차 결제 주간회의
- 일시: 2026년 11월 9일(월) 10:00
- 진행: 최유나
- 참석: 최유나, 김도현, 이서준
- 불참: 한예린

## 논의 내용
최유나는 결제팀 팀장이고, 김도현도 결제팀 소속이다. 이서준은 정산팀 소속으로, 정산 일정 공유를 위해 참석했다. 결제팀은 페이브릿지 프로젝트를 담당하고, 정산팀은 정산허브 프로젝트를 담당한다.

김도현은 페이브릿지의 결제 승인 속도가 지난주보다 15% 개선되었다고 보고했다. 이서준은 정산허브의 외부 감사 일정이 연말 마감과 겹친다고 설명했다. 그는 정산 마감 주간에는 배포를 피해 달라고 요청했고, 참석자 모두 동의했다.

회의에서는 장애 대응 절차도 함께 점검했다. 야간에 결제 오류가 급증하면 당직자가 30분 안에 원인을 1차로 분류하고, 고객 영향이 크면 바로 공지를 올리기로 했다. 지난달 장애 때는 공지가 늦어 고객 문의가 평소의 세 배로 늘었다. 다음 회의 전까지 당직표를 다시 정리하고, 연락이 닿지 않을 때의 대체 연락 순서도 문서로 남긴다.

## 결정 사항
- 결정 1: 페이브릿지 출시일을 12월 14일로 확정
- 결정 2: 정산허브 외부 감사 대응을 1월로 연기

## 액션 아이템
- 액션 1: 페이브릿지 부하 테스트 시나리오 작성 — 담당 김도현, 기한 11월 16일
- 액션 2: 정산허브 감사 자료 목록 정리 — 담당 이서준, 기한 11월 20일

한예린은 복귀 후 액션 1의 결과를 검토하기로 했다.

## 기타
회의록은 매주 월요일 오후까지 공유 폴더에 올린다. 결정 사항이 바뀌면 회의록을 새로 쓰지 않고 기존 문서에 변경 이력을 남긴다. 다음 회의는 11월 16일 같은 시간에 열며, 출시 전 마지막 점검 회의로 진행한다. 안건이 있으면 금요일까지 미리 알려 달라는 요청이 있었다.
""",
            "entities": [
                ("Meeting", "11월 2주차 결제 주간회의", []),
                ("Participant", "최유나", []),
                ("Participant", "김도현", []),
                ("Participant", "이서준", []),
                ("Participant", "한예린", []),
                ("Team", "결제팀", []),
                ("Team", "정산팀", []),
                ("Project", "페이브릿지", []),
                ("Project", "정산허브", []),
                ("Decision", "결정 1: 페이브릿지 출시일을 12월 14일로 확정", []),
                ("Decision", "결정 2: 정산허브 외부 감사 대응을 1월로 연기", []),
                ("ActionItem", "액션 1: 페이브릿지 부하 테스트 시나리오 작성", ["액션 1"]),
                ("ActionItem", "액션 2: 정산허브 감사 자료 목록 정리", []),
            ],
            "relations": [
                ("CHAIRED", "최유나", "11월 2주차 결제 주간회의", "- 회의명: 11월 2주차 결제 주간회의 … - 진행: 최유나"),
                ("ATTENDED", "최유나", "11월 2주차 결제 주간회의", "- 회의명: 11월 2주차 결제 주간회의 … - 참석: 최유나, 김도현, 이서준"),
                ("ATTENDED", "김도현", "11월 2주차 결제 주간회의", "- 회의명: 11월 2주차 결제 주간회의 … - 참석: 최유나, 김도현, 이서준"),
                ("ATTENDED", "이서준", "11월 2주차 결제 주간회의", "- 회의명: 11월 2주차 결제 주간회의 … - 참석: 최유나, 김도현, 이서준"),
                ("MEMBER_OF", "최유나", "결제팀", "최유나는 결제팀 팀장이고, 김도현도 결제팀 소속이다."),
                ("MEMBER_OF", "김도현", "결제팀", "최유나는 결제팀 팀장이고, 김도현도 결제팀 소속이다."),
                ("MEMBER_OF", "이서준", "정산팀", "이서준은 정산팀 소속으로, 정산 일정 공유를 위해 참석했다."),
                ("OWNS", "결제팀", "페이브릿지", "결제팀은 페이브릿지 프로젝트를 담당하고, 정산팀은 정산허브 프로젝트를 담당한다."),
                ("OWNS", "정산팀", "정산허브", "결제팀은 페이브릿지 프로젝트를 담당하고, 정산팀은 정산허브 프로젝트를 담당한다."),
                ("CONCERNS", "결정 1: 페이브릿지 출시일을 12월 14일로 확정", "페이브릿지", "- 결정 1: 페이브릿지 출시일을 12월 14일로 확정"),
                ("CONCERNS", "결정 2: 정산허브 외부 감사 대응을 1월로 연기", "정산허브", "- 결정 2: 정산허브 외부 감사 대응을 1월로 연기"),
                ("ASSIGNED_TO", "액션 1: 페이브릿지 부하 테스트 시나리오 작성", "김도현", "- 액션 1: 페이브릿지 부하 테스트 시나리오 작성 — 담당 김도현, 기한 11월 16일"),
                ("ACTION_FOR", "액션 1: 페이브릿지 부하 테스트 시나리오 작성", "페이브릿지", "- 액션 1: 페이브릿지 부하 테스트 시나리오 작성 — 담당 김도현, 기한 11월 16일"),
                ("ASSIGNED_TO", "액션 2: 정산허브 감사 자료 목록 정리", "이서준", "- 액션 2: 정산허브 감사 자료 목록 정리 — 담당 이서준, 기한 11월 20일"),
                ("ACTION_FOR", "액션 2: 정산허브 감사 자료 목록 정리", "정산허브", "- 액션 2: 정산허브 감사 자료 목록 정리 — 담당 이서준, 기한 11월 20일"),
            ],
        },
        {
            "n": 5, "ext": "md",
            "text": """\
# Sprint 41 Retrospective - Checkout Team

Facilitated by Hannah Becker. Attendees: Hannah Becker, Luis Ortega, Sam Whitley.

Hannah Becker and Luis Ortega are members of the Checkout Team. Sam Whitley is a member of the Payments Risk Team and joined as a guest.

## What went well
The Checkout Team owns Express Checkout v2, which shipped on time with no rollback. Conversion on mobile rose by 1.8 points in the first week.

## What did not go well
Fraud Shield, owned by the Payments Risk Team, flagged 3% of orders as false positives during the launch weekend. This caused 240 extra support tickets.

## Decisions
- Decision R-1: Express Checkout v2 keeps the address autofill
- Decision R-2: Fraud Shield moves to review mode for orders under 50 euros

## Action items

| ID | Action | Owner | Project | Due |
|---|---|---|---|---|
| R41-1 | add retry metrics to the payment step | Luis Ortega | Express Checkout v2 | 2026-11-27 |
| R41-2 | tune the false-positive threshold | Sam Whitley | Fraud Shield | 2026-12-04 |
""",
            "entities": [
                ("Meeting", "Sprint 41 Retrospective", []),
                ("Participant", "Hannah Becker", []),
                ("Participant", "Luis Ortega", []),
                ("Participant", "Sam Whitley", []),
                ("Team", "Checkout Team", []),
                ("Team", "Payments Risk Team", []),
                ("Project", "Express Checkout v2", []),
                ("Project", "Fraud Shield", []),
                ("Decision", "Decision R-1: Express Checkout v2 keeps the address autofill", []),
                ("Decision", "Decision R-2: Fraud Shield moves to review mode for orders under 50 euros", []),
                ("ActionItem", "R41-1", []),
                ("ActionItem", "R41-2", []),
            ],
            "relations": [
                ("CHAIRED", "Hannah Becker", "Sprint 41 Retrospective", "# Sprint 41 Retrospective - Checkout Team … Facilitated by Hannah Becker."),
                ("ATTENDED", "Hannah Becker", "Sprint 41 Retrospective", "# Sprint 41 Retrospective - Checkout Team … Sam Whitley."),
                ("ATTENDED", "Luis Ortega", "Sprint 41 Retrospective", "# Sprint 41 Retrospective - Checkout Team … Sam Whitley."),
                ("ATTENDED", "Sam Whitley", "Sprint 41 Retrospective", "# Sprint 41 Retrospective - Checkout Team … Sam Whitley."),
                ("MEMBER_OF", "Hannah Becker", "Checkout Team", "Hannah Becker and Luis Ortega are members of the Checkout Team."),
                ("MEMBER_OF", "Luis Ortega", "Checkout Team", "Hannah Becker and Luis Ortega are members of the Checkout Team."),
                ("MEMBER_OF", "Sam Whitley", "Payments Risk Team", "Sam Whitley is a member of the Payments Risk Team and joined as a guest."),
                ("OWNS", "Checkout Team", "Express Checkout v2", "The Checkout Team owns Express Checkout v2, which shipped on time with no rollback."),
                ("OWNS", "Payments Risk Team", "Fraud Shield", "Fraud Shield, owned by the Payments Risk Team, flagged 3% of orders as false positives during the launch weekend."),
                ("CONCERNS", "Decision R-1: Express Checkout v2 keeps the address autofill", "Express Checkout v2", "- Decision R-1: Express Checkout v2 keeps the address autofill"),
                ("CONCERNS", "Decision R-2: Fraud Shield moves to review mode for orders under 50 euros", "Fraud Shield", "- Decision R-2: Fraud Shield moves to review mode for orders under 50 euros"),
                ("ASSIGNED_TO", "R41-1", "Luis Ortega", "| R41-1 | add retry metrics to the payment step | Luis Ortega | Express Checkout v2 | 2026-11-27 |"),
                ("ACTION_FOR", "R41-1", "Express Checkout v2", "| R41-1 | add retry metrics to the payment step | Luis Ortega | Express Checkout v2 | 2026-11-27 |"),
                ("ASSIGNED_TO", "R41-2", "Sam Whitley", "| R41-2 | tune the false-positive threshold | Sam Whitley | Fraud Shield | 2026-12-04 |"),
                ("ACTION_FOR", "R41-2", "Fraud Shield", "| R41-2 | tune the false-positive threshold | Sam Whitley | Fraud Shield | 2026-12-04 |"),
            ],
        },
        {
            "n": 6, "ext": "txt",
            "text": """\
Notes: Kickoff with Alder & Finch Bank - 17 November 2026

Present
Corvid Analytics: Yara Nasser (chair), Mei Tanaka
Alder & Finch Bank: Gordon Hale

Background
Project Juniper is the fraud-analytics rollout that Corvid Analytics runs for Alder & Finch Bank. This kickoff follows the Discovery Workshop on 3 November, which Yara Nasser chaired and Gordon Hale attended. At that workshop the bank shared six months of anonymised card transactions.

Discussion
Gordon described the bank's current rule engine and its weekly false-positive review. He asked for model documentation before any production traffic is scored. Mei Tanaka confirmed that the first model card will be ready in January.

Decision
Decision K1: Project Juniper starts with the card-payments portfolio. Mortgage and savings products follow in a second phase.

Actions
J-1: data-access request for Project Juniper - Mei Tanaka - due 24 November
Yara Nasser will circulate these notes to both teams by Friday.
""",
            "entities": [
                ("Meeting", "Kickoff with Alder & Finch Bank", []),
                ("Meeting", "Discovery Workshop", []),
                ("Participant", "Yara Nasser", []),
                ("Participant", "Mei Tanaka", []),
                ("Participant", "Gordon Hale", ["Gordon"]),
                ("Team", "Corvid Analytics", []),
                ("Team", "Alder & Finch Bank", []),
                ("Project", "Project Juniper", []),
                ("Decision", "Decision K1: Project Juniper starts with the card-payments portfolio", []),
                ("ActionItem", "J-1: data-access request for Project Juniper", []),
            ],
            "relations": [
                ("CHAIRED", "Yara Nasser", "Kickoff with Alder & Finch Bank", "Notes: Kickoff with Alder & Finch Bank - 17 November 2026 … Yara Nasser (chair), Mei Tanaka"),
                ("ATTENDED", "Yara Nasser", "Kickoff with Alder & Finch Bank", "Notes: Kickoff with Alder & Finch Bank - 17 November 2026 … Alder & Finch Bank: Gordon Hale"),
                ("ATTENDED", "Mei Tanaka", "Kickoff with Alder & Finch Bank", "Notes: Kickoff with Alder & Finch Bank - 17 November 2026 … Alder & Finch Bank: Gordon Hale"),
                ("ATTENDED", "Gordon Hale", "Kickoff with Alder & Finch Bank", "Notes: Kickoff with Alder & Finch Bank - 17 November 2026 … Alder & Finch Bank: Gordon Hale"),
                ("MEMBER_OF", "Yara Nasser", "Corvid Analytics", "Corvid Analytics: Yara Nasser (chair), Mei Tanaka"),
                ("MEMBER_OF", "Mei Tanaka", "Corvid Analytics", "Corvid Analytics: Yara Nasser (chair), Mei Tanaka"),
                ("MEMBER_OF", "Gordon Hale", "Alder & Finch Bank", "Alder & Finch Bank: Gordon Hale"),
                ("OWNS", "Corvid Analytics", "Project Juniper", "Project Juniper is the fraud-analytics rollout that Corvid Analytics runs for Alder & Finch Bank."),
                ("CHAIRED", "Yara Nasser", "Discovery Workshop", "This kickoff follows the Discovery Workshop on 3 November, which Yara Nasser chaired and Gordon Hale attended."),
                ("ATTENDED", "Yara Nasser", "Discovery Workshop", "This kickoff follows the Discovery Workshop on 3 November, which Yara Nasser chaired and Gordon Hale attended."),
                ("ATTENDED", "Gordon Hale", "Discovery Workshop", "This kickoff follows the Discovery Workshop on 3 November, which Yara Nasser chaired and Gordon Hale attended."),
                ("CONCERNS", "Decision K1: Project Juniper starts with the card-payments portfolio", "Project Juniper", "Decision K1: Project Juniper starts with the card-payments portfolio."),
                ("ASSIGNED_TO", "J-1: data-access request for Project Juniper", "Mei Tanaka", "J-1: data-access request for Project Juniper - Mei Tanaka - due 24 November"),
                ("ACTION_FOR", "J-1: data-access request for Project Juniper", "Project Juniper", "J-1: data-access request for Project Juniper - Mei Tanaka - due 24 November"),
            ],
        },
    ],
}


# ---------------------------------------------------------------------------------------
# build
# ---------------------------------------------------------------------------------------

def is_word(c):
    return c.isascii() and c.isalnum()


def occurrences(text, surface):
    """Start offsets of `surface` in `text`; an ASCII letter or digit edge must not touch
    another ASCII letter or digit, so `Ann` never matches inside `Annual`."""
    out, i = [], text.find(surface)
    while i >= 0:
        j = i + len(surface)
        left_ok = not (is_word(surface[0]) and i > 0 and is_word(text[i - 1]))
        right_ok = not (is_word(surface[-1]) and j < len(text) and is_word(text[j]))
        if left_ok and right_ok:
            out.append(i)
        i = text.find(surface, i + 1)
    return out


def span_of(text, ev, where):
    """Character span of an evidence string: exact, or `start … end` (the end part is
    looked up after the start). Each part must occur exactly once from where it is sought."""
    if SEP in ev:
        head, tail = ev.split(SEP)
        a = text.find(head)
        assert a >= 0, f"{where}: evidence start not found: {head!r}"
        assert text.find(head, a + 1) < 0, f"{where}: evidence start is ambiguous: {head!r}"
        b = text.find(tail, a + len(head))
        assert b >= 0, f"{where}: evidence end not found after start: {tail!r}"
        return a, b + len(tail)
    a = text.find(ev)
    assert a >= 0, f"{where}: evidence not found: {ev!r}"
    assert text.find(ev, a + 1) < 0, f"{where}: evidence is ambiguous: {ev!r}"
    return a, a + len(ev)


def key_of(name):
    return " ".join(name.lower().split())


def check_doc(domain, schema, doc):
    did = f"{domain}_{doc['n']:02d}"
    text = doc["text"]
    etypes = {e["name"] for e in schema["entity_types"]}
    rtypes = {r["name"]: (r["source"], r["target"]) for r in schema["relation_types"]}
    assert MIN_CHARS <= len(text) <= MAX_CHARS, f"{did}: {len(text)} chars, want {MIN_CHARS}-{MAX_CHARS}"
    assert "…" not in text, f"{did}: the text must not contain the evidence separator"
    assert MIN_ENTS <= len(doc["entities"]) <= MAX_ENTS, f"{did}: {len(doc['entities'])} entities"
    assert MIN_RELS <= len(doc["relations"]) <= MAX_RELS, f"{did}: {len(doc['relations'])} relations"

    by_name, keys = {}, set()
    for ty, name, aliases in doc["entities"]:
        assert ty in etypes, f"{did}: unknown entity type {ty}"
        assert name not in by_name, f"{did}: duplicate entity {name!r}"
        assert key_of(name) not in keys, f"{did}: duplicate key {key_of(name)!r}"
        assert name == name.strip() and name, f"{did}: bad name {name!r}"
        by_name[name] = (ty, [name] + list(aliases))
        keys.add(key_of(name))

    # every mention of every surface, to tell a standalone mention from one inside a
    # longer mention of another entity ("Ostrava" inside "Ostrava Cycle Works s.r.o.")
    mentions = []
    for name, (_, surfaces) in by_name.items():
        for s in surfaces:
            mentions += [(i, i + len(s), name) for i in occurrences(text, s)]

    def standalone(name, s):
        out = []
        for i in occurrences(text, s):
            j = i + len(s)
            inside = any(o != name and a <= i and j <= b and (b - a) > (j - i) for a, b, o in mentions)
            if not inside:
                out.append(i)
        return out

    entities = []
    for ty, name, aliases in doc["entities"]:
        assert occurrences(text, name), f"{did}: entity name not in text: {name!r}"
        for al in aliases:
            assert al != name, f"{did}: alias equals name: {al!r}"
            assert standalone(name, al), f"{did}: alias {al!r} of {name!r} never occurs on its own"
        first = min((i, i + len(s)) for s in [name] + aliases for i in standalone(name, s)) if any(
            standalone(name, s) for s in [name] + aliases) else None
        assert first, f"{did}: {name!r} is only mentioned inside other entity names"
        entities.append({
            "type": ty, "name": name, "key": key_of(name), "aliases": list(aliases),
            "evidence": {"char_start": first[0], "char_end": first[1]},
        })

    seen, relations = set(), []
    for rel in doc["relations"]:
        ty, src, tgt, ev = rel[:4]
        flag = rel[4] if len(rel) > 4 else None
        where = f"{did} {ty}({src} -> {tgt})"
        assert ty in rtypes, f"{where}: unknown relation type"
        assert src in by_name and tgt in by_name, f"{where}: endpoint is not a gold entity"
        assert (by_name[src][0], by_name[tgt][0]) == rtypes[ty], f"{where}: endpoint types {by_name[src][0]}/{by_name[tgt][0]} != schema {rtypes[ty]}"
        assert src != tgt, f"{where}: self loop"
        assert (ty, src, tgt) not in seen, f"{where}: duplicate relation"
        seen.add((ty, src, tgt))
        a, b = span_of(text, ev, where)
        for end, label in ((src, "source"), (tgt, "target")):
            hit = any(a <= i and i + len(s) <= b for s in by_name[end][1] for i in occurrences(text, s))
            if not hit:
                assert flag == SELF, f"{where}: {label} is not mentioned in the evidence span"
        relations.append({"type": ty, "source": src, "target": tgt, "evidence": {"char_start": a, "char_end": b}})

    return {
        "id": did,
        "category": domain,
        "file": f"files/{did}.{doc['ext']}",
        "content_type": "text/markdown" if doc["ext"] == "md" else "text/plain",
        "source": f"self-authored-{domain}",
        "entities": entities,
        "relations": relations,
    }


def has_hangul(s):
    return any("가" <= c <= "힣" for c in s)


def check_schema(domain, schema):
    ents, rels = schema["entity_types"], schema["relation_types"]
    assert 4 <= len(ents) <= 6, f"{domain}: {len(ents)} entity types"
    assert 5 <= len(rels) <= 8, f"{domain}: {len(rels)} relation types"
    names = {e["name"] for e in ents}
    assert not names <= {"Person", "Organization", "Location"}, f"{domain}: schema needs domain types"
    for e in ents:
        assert e["description"] and e["keys"] == ["name"], domain
        assert e["properties"]["name"] == {"type": "string", "required": True}, domain
        extra = [p for p in e["properties"] if p != "name"]
        assert len(extra) <= 3, f"{domain}.{e['name']}: too many properties"
        assert all(not e["properties"][p].get("required") for p in extra), domain
    for r in rels:
        assert r["name"].isupper() and r["source"] in names and r["target"] in names, f"{domain}: {r}"


def dump(path, obj):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(json.dumps(obj, ensure_ascii=False, indent=1, sort_keys=True) + "\n")


def build():
    rows = []
    for domain in sorted(DOMAINS):
        spec = DOMAINS[domain]
        schema = spec["schema"]
        check_schema(domain, schema)
        docs = spec["docs"]
        assert [d["n"] for d in docs] == list(range(1, 7)), f"{domain}: want docs 1-6"
        korean = [d["n"] for d in docs if has_hangul(d["text"])]
        assert len(korean) == 1, f"{domain}: want exactly one Korean document, got {korean}"
        gold = [check_doc(domain, schema, d) for d in docs]

        base = os.path.join(ROOT, domain)
        files_dir = os.path.join(base, "test", "files")
        os.makedirs(files_dir, exist_ok=True)
        wanted = set()
        for d, g in zip(docs, gold):
            name = os.path.basename(g["file"])
            wanted.add(name)
            with open(os.path.join(files_dir, name), "w", encoding="utf-8", newline="\n") as f:
                f.write(d["text"])
        for stale in sorted(set(os.listdir(files_dir)) - wanted):
            os.remove(os.path.join(files_dir, stale))
        dump(os.path.join(base, "schema.json"), schema)
        dump(os.path.join(base, "test", "gold.json"), {"split": "test", "docs": gold})
        dump(os.path.join(base, "manifest.json"), {
            "dataset_name": f"domain-{domain}",
            "version": "1.0.0",
            "schema": "schema.json",
            "splits": {"test": "test/gold.json"},
            "sources": [{
                "id": f"self-authored-{domain}",
                "kind": "self-authored",
                "license": "Apache-2.0",
                "commercial_use": True,
                "tool": "scripts/build_domain_bench.py",
                "notes": "Fictional documents written for this project. Names, companies, patients and events are invented.",
            }],
        })
        rows.append((domain, len(gold), sum(len(g["entities"]) for g in gold), sum(len(g["relations"]) for g in gold)))

    print(f"{'domain':<10} {'docs':>5} {'entities':>9} {'relations':>10}")
    for r in rows:
        print(f"{r[0]:<10} {r[1]:>5} {r[2]:>9} {r[3]:>10}")
    print(f"{'total':<10} {sum(r[1] for r in rows):>5} {sum(r[2] for r in rows):>9} {sum(r[3] for r in rows):>10}")


if __name__ == "__main__":
    try:
        build()
    except AssertionError as e:
        print(f"build_domain_bench: check failed: {e}", file=sys.stderr)
        sys.exit(1)
