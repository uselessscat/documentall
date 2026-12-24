Fictional card policy
=====================

.. note::

   Synthetic material for the tests. Its obligation is OBL-07.

Evidence identifies the branch and the loan.
A link to the `expected results`_ section is preserved.

Expected results
----------------

.. list-table::
   :header-rows: 1

   * - Case
     - Result
   * - Missing card
     - Rejection with E-NO-CARD
   * - Valid card
     - Link to card, branch and date

The record contains:

- Loan identity.
- Evidence:

  - Branch.
  - Date.

.. code-block:: text

   loan: example-01
     result: "recorded"
     delimiter: """
   @OBL-07 # literal example text
